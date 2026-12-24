//! Shows players the outline of their selection, with entities only their client knows. Nothing
//! runs while nobody has it switched on.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use souledit_commands::outline::{Mark, frame, marks};
use souledit_commands::session::{Sender, Slot};
use souledit_commands::settings::Outline as Settings;
use souledit_core::common::pos::BlockBox;
use soulkit_server::sdk::abi::players::PlayerPosition;
use soulkit_server::sdk::nbt::{Compound, Nbt};
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{FakeEntity, raw};
use soulkit_server::worlds;

use crate::server::Shared;

/// Ticks between two looks at a selection.
const PERIOD_TICKS: u64 = 2;
/// Long lines are cut around the cell of this size the player is in, so that they only change
/// when the player has walked on.
const CELL: f64 = 32.0;
/// How far the client draws displays, in units of 64 blocks: beyond every view distance.
const VIEW_RANGE: f32 = 16.0;

/// The players who are shown an outline now.
#[derive(Debug, Default)]
pub struct Drawn(Mutex<HashSet<u128>>);

impl Drawn {
    fn players(&self) -> MutexGuard<'_, HashSet<u128>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The outline of one player.
struct Outline {
    player: Player,
    slot: Arc<Slot>,
    /// The world the player was in last, with its id.
    world: Option<(WorldKey, String)>,
    seen: Option<Seen>,
    lines: Lines,
}

/// Marks that one player sees. They disappear with this.
#[derive(Debug, Default)]
pub struct Lines(Vec<(Mark, FakeEntity)>);

/// From where somebody sees marks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    world: WorldKey,
    cell: [f64; 3],
    reach: f64,
}

/// A world as two numbers that can be compared.
type WorldKey = (u32, u32);

/// What the shown outline was made from.
#[derive(Clone, Copy, PartialEq)]
struct Seen {
    spot: Spot,
    version: u64,
}

/// What comes after a look.
enum Next {
    GoOn,
    /// The player has switched it off.
    Off,
    /// The player has left.
    Gone,
}

/// Starts to show a player's outline if it is switched on and not shown yet.
pub fn follow(shared: &Arc<Shared>, slot: &Arc<Slot>) -> Result<()> {
    let Sender::Player(player) = slot.sender() else {
        return Ok(());
    };
    if !is_on(shared, slot) || !shared.drawn.players().insert(player) {
        return Ok(());
    }
    let outline = Outline {
        player: Player::new(Uuid::from_u128(player)),
        slot: Arc::clone(slot),
        world: None,
        seen: None,
        lines: Lines::default(),
    };
    look_later(Arc::clone(shared), outline)
}

fn is_on(shared: &Shared, slot: &Slot) -> bool {
    let drawn = slot.with(|session| session.selections.drawn);
    slot.is_ready() && drawn.unwrap_or_else(|| shared.state.settings().selection.draw_default)
}

fn look_later(shared: Arc<Shared>, mut outline: Outline) -> Result<()> {
    scheduler::run_on(Owner::Background, PERIOD_TICKS, move |_| {
        let next = outline.look(&shared);
        if matches!(next, Next::GoOn) {
            return look_later(shared, outline);
        }
        let slot = Arc::clone(&outline.slot);
        drop(outline);
        if let Sender::Player(player) = slot.sender() {
            shared.drawn.players().remove(&player);
        }
        // It may have been switched on again before we gave up our place.
        if matches!(next, Next::Off) {
            follow(&shared, &slot)?;
        }
        Ok(())
    })?;
    Ok(())
}

const fn handle((index, generation): WorldKey) -> WorldHandle {
    WorldHandle { index, generation }
}

impl Outline {
    fn look(&mut self, shared: &Shared) -> Next {
        let Ok(at) = self.player.position() else {
            return Next::Gone;
        };
        if !is_on(shared, &self.slot) {
            return Next::Off;
        }
        let version = self.slot.with(|session| session.selections.version());
        let seen = Seen {
            spot: Spot::of(&at),
            version,
        };
        if self.seen != Some(seen) {
            self.seen = Some(seen);
            self.draw(seen.spot, &shared.state.settings().outline);
        }
        Next::GoOn
    }

    fn draw(&mut self, spot: Spot, settings: &Settings) {
        let world = spot.world;
        if self.world.as_ref().is_none_or(|(known, _)| *known != world) {
            self.lines.clear();
            self.world = worlds::name(World(handle(world))).map(|name| (world, name.id));
        }
        let selection = self.world.as_ref().and_then(|(_, id)| {
            let selection = |s: &souledit_commands::session::Session| s.selections.get(id).cloned();
            self.slot.with(selection)
        });
        let wanted = selection.map_or_else(Vec::new, |selection| {
            marks(&selection, spot.middle(), spot.reach)
        });
        self.lines.draw(wanted, &self.player, spot, settings);
    }
}

impl Spot {
    /// Where a player is.
    pub fn of(at: &PlayerPosition) -> Self {
        // One chunk less than the client has, so that no line hangs in an unloaded chunk.
        let chunks = raw::worlds::view_distance(at.world).unwrap_or(10);
        Self {
            world: (at.world.index, at.world.generation),
            cell: [at.eye.x, at.eye.y, at.eye.z].map(|n| (n / CELL).floor()),
            reach: f64::from((chunks - 1).max(2)) * 16.0,
        }
    }

    /// The frame around a box as it is seen from here.
    pub fn frame(&self, area: BlockBox) -> Vec<Mark> {
        frame(area, self.middle(), self.reach)
    }

    fn middle(&self) -> [f64; 3] {
        self.cell.map(|n| (n + 0.5) * CELL)
    }
}

impl Lines {
    /// Takes all away.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Shows a player these marks and no others.
    pub fn draw(
        &mut self,
        mut wanted: Vec<Mark>,
        player: &Player,
        spot: Spot,
        settings: &Settings,
    ) {
        // What stays the same is not sent again.
        self.0.retain(|(shown, _)| {
            let place = wanted.iter().position(|mark| mark == shown);
            place.map(|place| wanted.swap_remove(place)).is_some()
        });
        for mark in wanted {
            // Fails when the player leaves, or when the server allows no more of them: some are
            // missing then.
            let Ok(entity) = show(&mark, player, spot, settings) else {
                break;
            };
            self.0.push((mark, entity));
        }
    }
}

fn show(mark: &Mark, player: &Player, spot: Spot, settings: &Settings) -> Result<FakeEntity> {
    let pose = mark.pose(settings);
    let floats = |values: &[f32]| Nbt::List(values.iter().map(|&n| Nbt::Float(n)).collect());
    let data = Compound::new()
        .with(
            "block_state",
            Nbt::Compound(Compound::new().with("Name", Nbt::String(pose.block.to_owned()))),
        )
        .with(
            "transformation",
            Nbt::Compound(
                Compound::new()
                    .with("translation", floats(&pose.corner))
                    .with("left_rotation", floats(&pose.rotation))
                    .with("scale", floats(&pose.scale))
                    .with("right_rotation", floats(&[0.0, 0.0, 0.0, 1.0])),
            ),
        )
        .with(
            "brightness",
            Nbt::Compound(
                Compound::new()
                    .with("sky", Nbt::Int(15))
                    .with("block", Nbt::Int(15)),
            ),
        )
        .with("view_range", Nbt::Float(VIEW_RANGE))
        .to_bytes();
    let [x, y, z] = pose.at;
    let at = Location {
        world: handle(spot.world),
        pos: Vec3 { x, y, z },
        yaw: 0.0,
        pitch: 0.0,
    };
    let entity = FakeEntity::builder(Key::of("minecraft:block_display")?, at)
        .nbt(&data)
        .range(spot.reach * 2.0)
        .spawn()?;
    entity.show(&player.view())?;
    Ok(entity)
}
