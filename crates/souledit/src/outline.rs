//! Shows players the outline of their selection, with entities only their client knows. Nothing
//! runs while nobody has it switched on.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use souledit_commands::outline::{Mark, marks};
use souledit_commands::session::{Sender, Slot};
use souledit_commands::settings::Outline as Settings;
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
    shown: Vec<(Mark, FakeEntity)>,
}

/// A world as two numbers that can be compared.
type WorldKey = (u32, u32);

/// What the shown outline was made from.
#[derive(Clone, Copy, PartialEq)]
struct Seen {
    world: WorldKey,
    version: u64,
    cell: [f64; 3],
    reach: f64,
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
        shown: Vec::new(),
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
        // One chunk less than the client has, so that no line hangs in an unloaded chunk.
        let chunks = raw::worlds::view_distance(at.world).unwrap_or(10);
        let seen = Seen {
            world: (at.world.index, at.world.generation),
            version,
            cell: [at.eye.x, at.eye.y, at.eye.z].map(|n| (n / CELL).floor()),
            reach: f64::from((chunks - 1).max(2)) * 16.0,
        };
        if self.seen != Some(seen) {
            self.seen = Some(seen);
            self.draw(&seen, &shared.state.settings().outline);
        }
        Next::GoOn
    }

    fn draw(&mut self, seen: &Seen, settings: &Settings) {
        if self
            .world
            .as_ref()
            .is_none_or(|(world, _)| *world != seen.world)
        {
            self.shown.clear();
            self.world =
                worlds::name(World(handle(seen.world))).map(|world| (seen.world, world.id));
        }
        let selection = self.world.as_ref().and_then(|(_, id)| {
            let selection = |s: &souledit_commands::session::Session| s.selections.get(id).cloned();
            self.slot.with(selection)
        });
        let middle = seen.cell.map(|n| (n + 0.5) * CELL);
        let mut wanted =
            selection.map_or_else(Vec::new, |selection| marks(&selection, middle, seen.reach));
        // What stays the same is not sent again.
        self.shown.retain(|(shown, _)| {
            let place = wanted.iter().position(|mark| mark == shown);
            place.map(|place| wanted.swap_remove(place)).is_some()
        });
        for mark in wanted {
            // Fails when the player leaves, or when the server allows no more of them: the
            // outline is incomplete then.
            let Ok(entity) = self.show(&mark, seen, settings) else {
                break;
            };
            self.shown.push((mark, entity));
        }
    }

    fn show(&self, mark: &Mark, seen: &Seen, settings: &Settings) -> Result<FakeEntity> {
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
            world: handle(seen.world),
            pos: Vec3 { x, y, z },
            yaw: 0.0,
            pitch: 0.0,
        };
        let entity = FakeEntity::builder(Key::of("minecraft:block_display")?, at)
            .nbt(&data)
            .range(seen.reach * 2.0)
            .spawn()?;
        entity.show(&self.player.view())?;
        Ok(entity)
    }
}
