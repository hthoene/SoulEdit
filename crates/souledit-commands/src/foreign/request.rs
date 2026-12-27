//! From the request of a plugin to the edit that a command would give.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use souledit_core::clipboard::{Clipboard, Content, Copy, Filter, HeldClipboard};
use souledit_core::common::context::{Context, Held, NoBlock};
use souledit_core::common::pos::{BlockBox, BlockPos, SectionPos};
use souledit_core::common::section::Section;
use souledit_core::common::shape::Shape;
use souledit_core::common::slant::Pose;
use souledit_core::common::state::{Axis, StateTable, Turn};
use souledit_core::common::tables::Tables;
use souledit_core::engine::{Recorder, Urgency};
use souledit_core::history::{self, EditInfo, HistoryError, KeepLimits, Paid};
use souledit_core::mask::{self, MaskPlan};
use souledit_core::op::{BlockOperation as _, Clipped, EntityOperation, Fill, Given, Operation};
use souledit_core::parse::ParseError;
use souledit_core::pattern::{self, Pattern};
use soulkit::message::Message;
use soulkit::selection::Area;

use super::building::BuildPart;
use super::clipboards::blocks_of;
use super::{About, Clipboards, Found, Placed, Plugin};
use crate::blocks::DATA;
use crate::clipboard::pasting::{Parts, paste_into};
use crate::clipboard::{air, refused};
use crate::edit::{Region, inside, is_restricted, keep_limits};
use crate::exchange::select;
use crate::global_mask::KeptOut;
use crate::limits::{Limit, Limits, UNLIMITED};
use crate::session::{Selections, Sender, Sessions, Slot};
use crate::{Host, NewEdit, State};

/// So many characters of an edit are noted in the history to recognise it by.
const MOST_NOTED: usize = 200;

/// An edit as another plugin asks for it. What is `None` depends on whether there is a player.
#[derive(Clone, Debug)]
pub struct EditRequest {
    /// The id the plugin has made up for it.
    pub id: u128,
    /// What to do.
    pub step: Step,
    /// For whom.
    pub player: Option<u128>,
    /// Whether to leave out what the player may not change; without a player `false`, otherwise
    /// `true`.
    pub protect: Option<bool>,
    /// Whether the player pays for the blocks, where the settings have players pay; without a
    /// player `false`, otherwise `true`.
    pub pay: Option<bool>,
    /// The most blocks it may change. It never lifts the limit that holds anyway.
    pub limit: Option<u64>,
    /// Who can take it back: without a player the plugin, otherwise the player.
    pub keeper: Option<Keeper>,
    /// Whether the player is told how it went, as after a command; `false` if nothing is said.
    pub tell: Option<bool>,
}

impl EditRequest {
    /// Who can take the edit back.
    pub fn keeper(&self) -> Keeper {
        let default = self.player.map_or(Keeper::Plugin, |_| Keeper::Player);
        self.keeper.unwrap_or(default)
    }
}

/// What an edit does. A new one is a variant here and an arm in [`Around::edit`].
#[derive(Clone, Debug)]
pub enum Step {
    /// Puts a pattern on an area.
    Set {
        /// The id of the world.
        world: String,
        /// Where.
        area: Area,
        /// With what, as a player types it.
        pattern: String,
        /// Which blocks, as a player types it; all without one.
        mask: Option<String>,
        /// The clipboard that `#clipboard` means.
        clipboard: Option<String>,
    },
    /// Puts a clipboard into a world.
    Paste(Pasting),
    /// Puts sections into a world.
    Blocks {
        /// The id of the world.
        world: String,
        /// The blocks.
        sections: Vec<Placed>,
    },
    /// Several parts, each on what the ones before have left.
    Build {
        /// The id of the world.
        world: String,
        /// What the history calls it.
        name: String,
        /// The parts, at least one.
        parts: Vec<BuildPart>,
    },
}

/// How a clipboard is pasted.
#[derive(Clone, Debug)]
pub struct Pasting {
    /// Its name.
    pub clipboard: String,
    /// The id of the world.
    pub world: String,
    /// Where its origin comes to lie.
    pub at: BlockPos,
    /// The axis along which it is mirrored, before it is turned.
    pub flip: Option<Axis>,
    /// By how many degrees it is turned about the vertical axis, as with `//rotate`.
    pub turn: f64,
    /// Whether air is pasted.
    pub air: bool,
    /// Whether entities are.
    pub entities: bool,
    /// Whether biomes are.
    pub biomes: bool,
    /// Which of its blocks, as a player types it; all without one.
    pub mask: Option<String>,
}

/// What another plugin copies.
#[derive(Clone, Debug)]
pub struct CopyRequest {
    /// The name of the clipboard.
    pub name: String,
    /// The id of the world.
    pub world: String,
    /// What to copy.
    pub area: Area,
    /// The block that lies where it is pasted; without one the lowest corner.
    pub origin: Option<BlockPos>,
    /// What does not match becomes air.
    pub mask: Option<String>,
    /// Whether entities are copied.
    pub entities: bool,
    /// Whether biomes are.
    pub biomes: bool,
}

/// A clipboard that a copy fills.
#[derive(Debug)]
pub struct Copying {
    name: String,
    clipboard: Arc<Clipboard>,
    limits: Limits,
}

impl Copying {
    /// The clipboard once the edit is over, or why there is none; `None` if somebody has ended it.
    pub fn end(self) -> Result<(Found, String, HeldClipboard), Option<Message>> {
        if let Err(missing) = self.clipboard.content() {
            return Err(refused(missing, &self.limits));
        }
        let held = HeldClipboard::new(self.clipboard);
        let found = Found {
            clipboard: Some(About::of(&self.name, &held)),
            ..Found::default()
        };
        Ok((found, self.name, held))
    }
}

/// Whose history an edit goes into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeper {
    /// That of the plugin.
    Plugin,
    /// That of the player, whose `//undo` takes it back.
    Player,
    /// Nobody's, as with `//fast`.
    Nobody,
}

/// What a text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    /// A pattern.
    Pattern,
    /// A mask.
    Mask,
}

impl TextKind {
    /// The field of a request with such a text.
    pub const fn field(self) -> &'static str {
        match self {
            Self::Pattern => "pattern",
            Self::Mask => "mask",
        }
    }
}

/// Why an order is not taken. Nothing has happened then.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// This field only makes sense together with a player: a mistake in the calling plugin.
    NeedsPlayer(&'static str),
    /// What is wrong with this field, another such mistake.
    Wrong(&'static str, String),
    /// There is no such thing.
    NotFound(&'static str),
    /// It is more than is allowed, perhaps with the limit.
    Limit(String, Option<u64>),
    /// Nothing can be put into the clipboard any more.
    Closed,
    /// The name of a file cannot be used.
    BadFile(Message),
    /// Something else, one sentence.
    Failed(String),
    /// The area is none, or lies outside the world: a mistake in the calling plugin.
    BadArea(Message),
    /// The world is not loaded.
    NotLoaded(String),
    /// A pattern or mask cannot be read.
    Unreadable {
        /// Which of the two.
        kind: TextKind,
        /// The faulty characters of the text; empty where something is missing.
        at: Range<usize>,
        /// What is wrong there.
        what: Message,
    },
    /// The player is not in the game.
    Offline,
    /// The player has only just come, and their session is still being read. The same can be asked for
    /// again.
    Loading,
    /// The plugin has as many open orders as it may have, which are so many.
    TooMany(usize),
    /// `SoulEdit` is about to stop.
    Stopping,
    /// This is wrong with one part of a build, counted from 0.
    InPart(usize, Box<Refused>),
}

/// The session of a player who is in the game. The server is only asked whether they are if there is
/// none that can be used.
pub fn present(
    sessions: &Sessions,
    player: u128,
    is_online: impl FnOnce(u128) -> bool,
) -> Result<Arc<Slot>, Refused> {
    sessions.present(player).ok_or_else(|| {
        if is_online(player) {
            Refused::Loading
        } else {
            Refused::Offline
        }
    })
}

/// What an edit of an agent is bound to, besides what holds for all edits.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bound {
    /// The player for whom the agent builds: what they may not type counts, and what their
    /// session limits them to.
    pub player: Option<u128>,
    /// Nothing outside of it changes. Whoever carries the edit out also has to keep its
    /// [`Allowed`](souledit_core::engine::Allowed) to it.
    pub area: Option<BlockBox>,
}

/// What an edit goes by besides its request.
#[derive(Clone, Copy)]
pub struct Around<'a> {
    /// The server, whoever its sender is.
    pub host: &'a dyn Host,
    /// Settings and sessions.
    pub state: &'a State,
    /// The blocks and biomes of the server.
    pub tables: &'a Tables,
    /// The most blocks that an edit without a player may change.
    pub max_changed: u64,
    /// The clipboards of all plugins.
    pub clipboards: &'a Clipboards,
    /// The time in milliseconds since 1970.
    pub time_ms: u64,
    /// The time in milliseconds of a clock that never goes back.
    pub now_ms: u64,
    /// Of the random choices of the edit.
    pub seed: u64,
    /// For whom and where an agent builds.
    pub bound: Bound,
}

impl std::fmt::Debug for Around<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Around")
            .field("max_changed", &self.max_changed)
            .field("time_ms", &self.time_ms)
            .field("seed", &self.seed)
            .finish_non_exhaustive()
    }
}

/// An edit of another plugin.
#[derive(Debug)]
pub struct ForeignEdit {
    /// The edit as a command would order it, but its `recording` is always `None`: see `keeping`.
    pub edit: NewEdit,
    /// Who keeps what it replaces; `None` for an edit that cannot be taken back.
    pub keeping: Option<Keeping>,
    /// The player it is for, whose permissions say which blocks it may place.
    pub player: Option<u128>,
    /// The player who has to be allowed to change a block; without one all are changed.
    pub protected_for: Option<u128>,
    /// The player who pays for it, if they have to for their own edits.
    pub payer: Option<u128>,
    /// The player who is told how it went, with [`finished`](crate::edit::finished).
    pub told: Option<u128>,
    /// Whether a part of it was left out because it lies outside of the [area](Bound::area).
    pub is_cut: bool,
}

/// What the history notes about an edit, and where. It holds on to the session, so it does not
/// matter whether the player is still there.
#[derive(Debug)]
pub struct Keeping {
    slot: Arc<Slot>,
    info: EditInfo,
    keep: KeepLimits,
}

impl Keeping {
    /// What the history notes.
    pub const fn info(&self) -> &EditInfo {
        &self.info
    }

    /// Who records the edit, and how it is paid. Touches files unless [`is_open`](Self::is_open).
    pub fn recorder(
        self,
        sessions: &Sessions,
        names: history::Tables,
        paid: Option<Paid>,
    ) -> Result<Box<dyn Recorder>, HistoryError> {
        let history = sessions.history(&self.slot)?;
        let recorder = history.recorder(self.info, names, self.keep);
        Ok(Box::new(recorder.paid(paid)))
    }

    /// Whether the history has been opened already.
    pub fn is_open(&self) -> bool {
        self.slot.history().is_some()
    }
}

impl Around<'_> {
    /// The edit that a plugin asks for. Reads no file and no world.
    pub fn edit(&self, plugin: &Plugin, request: EditRequest) -> Result<ForeignEdit, Refused> {
        let player = request.player.map(|id| self.player(id)).transpose()?;
        let needs_player = [
            ("protect", request.protect == Some(true)),
            ("pay", request.pay == Some(true)),
            ("history", request.keeper == Some(Keeper::Player)),
            ("tell", request.tell == Some(true)),
        ];
        let wrong = needs_player.iter().find(|(_, is_asked)| *is_asked);
        if let (None, Some((field, _))) = (&player, wrong) {
            return Err(Refused::NeedsPlayer(field));
        }
        let keeper = request.keeper();
        if let Some(id) = self.bound.player {
            self.player(id)?;
        }
        let settings = self.state.settings();
        let limits = |who: Option<&Arc<Slot>>| {
            let may = |node: &str| who.is_some_and(|slot| self.host.has(slot.sender(), node));
            settings.limits.of(may)
        };
        let (noted, (region, operation, entities)) = match request.step {
            Step::Set {
                world,
                area,
                pattern,
                mask,
                clipboard,
            } => {
                let noted = match &mask {
                    Some(mask) => format!("{}: replace {mask} {pattern}", plugin.id()),
                    None => format!("{}: set {pattern}", plugin.id()),
                };
                let held = clipboard.map(|name| self.clipboards.held(plugin, &name, self.now_ms));
                let held = held.transpose()?;
                let texts = (&*pattern, mask.as_deref());
                (noted, self.set((world, area), texts, held.as_ref())?)
            }
            Step::Paste(pasting) => {
                let noted = format!("{}: paste {}", plugin.id(), pasting.clipboard);
                let most = limits(player.as_ref()).get(Limit::Entities);
                (noted, self.paste(plugin, pasting, most)?)
            }
            Step::Blocks { world, sections } => {
                let noted = format!("{}: blocks", plugin.id());
                (noted, self.blocks(world, sections)?)
            }
            Step::Build { world, name, parts } => {
                let noted = format!("{}: {name}", plugin.id());
                (noted, self.build(plugin, world, parts)?)
            }
        };
        let whole = operation.bounds();
        let (region, operation) = self.bounded(region, operation)?;
        let is_cut = operation.bounds() != whole;
        let most = player.as_ref().map_or(self.max_changed, |slot| {
            let own = slot.with(|session| session.change_limit);
            let groups = limits(Some(slot)).get(Limit::Changes);
            let most = own.map_or(groups, |own| own.min(groups));
            self.bound
                .player
                .map_or(most, |_| most.min(self.max_changed))
        });
        let limit = request.limit.map_or(most, |asked| asked.min(most));

        let keeper = match keeper {
            Keeper::Nobody => None,
            Keeper::Plugin => {
                let slot = self.state.sessions.join(plugin.sender());
                Some((slot, plugin.uuid(), limits(None)))
            }
            Keeper::Player => (player.as_ref().zip(request.player))
                .map(|(slot, id)| (Arc::clone(slot), id, limits(Some(slot)))),
        };
        let keeping = keeper.map(|(slot, whose, limits)| Keeping {
            info: EditInfo {
                id: request.id,
                player: whose,
                time_ms: self.time_ms,
                seed: self.seed,
                bounds: region.shape.bounds(),
                world: self.state.worlds.key(&region.world),
                command: noted.chars().take(MOST_NOTED).collect(),
            },
            keep: keep_limits(&limits),
            slot,
        });

        let protects = request.protect.unwrap_or(player.is_some());
        let protected_for = player.as_ref().filter(|slot| {
            let chosen = slot.with(|session| session.passes_regions);
            let has = |node: &str| self.host.has(slot.sender(), node);
            protects && is_restricted(&settings, chosen, has)
        });
        Ok(ForeignEdit {
            edit: NewEdit {
                limit: Some(limit).filter(|&limit| limit != UNLIMITED),
                generate: settings.chunks.generate_missing,
                ..new_edit(region, operation, entities)
            },
            keeping,
            player: request.player,
            protected_for: protected_for.and(request.player),
            payer: request.player.filter(|_| request.pay != Some(false)),
            told: request.player.filter(|_| request.tell == Some(true)),
            is_cut,
        })
    }

    /// Whether a text can be read, without an area to use it in.
    pub fn check(&self, kind: TextKind, text: &str) -> Result<(), Refused> {
        let place = Area::Cuboid([BlockPos::new(0, 0, 0); 2]);
        let context = self.context("", shape_of("", place)?, None);
        match kind {
            TextKind::Pattern => read_pattern(text, &context).map(drop),
            TextKind::Mask => read_mask(text, &context).map(drop),
        }
    }

    /// The session of a player who is in the game.
    pub(super) fn player(&self, id: u128) -> Result<Arc<Slot>, Refused> {
        present(&self.state.sessions, id, |id| self.host.is_online(id))
    }

    /// The limits of an edit without a player.
    pub(super) fn default_limits(&self) -> Limits {
        self.state.settings().limits.of(|_| false)
    }

    /// One of the limits of an agent's edit. Whoever builds for a player has theirs as well.
    pub(super) fn most(&self, limit: Limit) -> u64 {
        let most = self.default_limits().get(limit);
        let of_player = self.bound.player.map(|id| {
            let may = |node: &str| self.host.has(Sender::Player(id), node);
            self.state.settings().limits.of(may).get(limit)
        });
        of_player.map_or(most, |of_player| of_player.min(most))
    }

    /// The part of an operation that lies in the area of the agent, limited to what the player for
    /// whom it builds has set with `//gmask` and `//gsmask`.
    fn bounded(
        &self,
        region: Region,
        operation: Operation,
    ) -> Result<(Region, Operation), Refused> {
        let (region, operation) = match (self.bound.area, operation) {
            (Some(area), Operation::Block(operation)) => {
                let clipped = Clipped::new(operation, &area).ok_or_else(|| {
                    let [min, max] = [area.min(), area.max()];
                    Refused::Failed(format!(
                        "all of it lies outside of the area this agent may build in, from {} {} {} to \
                         {} {} {}",
                        min.x, min.y, min.z, max.x, max.y, max.z
                    ))
                })?;
                let shape = Arc::new(clipped.bounds());
                (
                    Region { shape, ..region },
                    Operation::Block(Box::new(clipped)),
                )
            }
            (_, operation) => (region, operation),
        };
        let Some(id) = self.bound.player else {
            return Ok((region, operation));
        };
        let masks = self
            .player(id)?
            .with(|session| session.global_masks.clone());
        let context = self.context(&region.world, Arc::clone(&region.shape), None);
        let read = |text: &str| read_mask(text, &context);
        let operation = masks.limit(operation, &context, read)?;
        Ok((region, operation))
    }

    /// The part of a shape that lies in a world.
    pub(super) fn inside(&self, world: String, shape: Arc<dyn Shape>) -> Result<Region, Refused> {
        inside(self.host, world.clone(), shape).map_err(|why| {
            // Asked only now: each question about a world takes the server a moment.
            if self.host.heights(&world).is_none() {
                return Refused::NotLoaded(world);
            }
            Refused::BadArea(why)
        })
    }

    fn set(
        &self,
        (world, area): (String, Area),
        (pattern, mask): (&str, Option<&str>),
        clipboard: Option<&HeldClipboard>,
    ) -> Result<Change, Refused> {
        let shape = shape_of(&world, area)?;
        let context = self.context(&world, Arc::clone(&shape), clipboard);
        let region = self.inside(world, shape)?;
        // In the order of `//replace`, so that both make the same random choices.
        let mask = mask.map(|mask| read_mask(mask, &context)).transpose()?;
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: mask.map(|mask| mask.into_mask(&context.states)),
            pattern: read_pattern(pattern, &context)?,
            shared: Arc::clone(&context.shared),
        };
        Ok((region, Operation::Block(Box::new(fill)), None))
    }

    pub(super) fn paste(
        &self,
        plugin: &Plugin,
        order: Pasting,
        most: u64,
    ) -> Result<Change, Refused> {
        let held = (self.clipboards).held(plugin, &order.clipboard, self.now_ms)?;
        let held = turned(&order, &held, most)?;
        let covered: Arc<dyn Shape> = Arc::new(held.bounds_at(order.at));
        let context = self.context(&order.world, Arc::clone(&covered), Some(&held));
        let region = self.inside(order.world, covered)?;
        let mask = order.mask.as_deref();
        let parts = Parts {
            air: order.air,
            void: false,
            mask: mask.map(|mask| read_mask(mask, &context)).transpose()?,
            biomes: order.biomes,
            entities: order.entities,
        };
        let (operation, entities) = paste_into(&region, &held, order.at, (parts, most), &context);
        Ok((region, operation, entities))
    }

    fn blocks(&self, world: String, sections: Vec<Placed>) -> Result<Change, Refused> {
        let (all, sections) = read_sections(sections, &self.tables.states)?;
        let region = self.inside(world, Arc::new(all))?;
        let given = Given::new(sections, region.shape.bounds());
        Ok((region, Operation::Block(Box::new(given)), None))
    }

    /// The edit that copies a part of a world, and what it fills.
    pub fn copy(
        &self,
        plugin: &Plugin,
        order: CopyRequest,
    ) -> Result<(ForeignEdit, Copying), Refused> {
        self.clipboards.check_room(plugin, &order.name)?;
        let shape = shape_of(&order.world, order.area)?;
        let context = self.context(&order.world, Arc::clone(&shape), None);
        let region = self.inside(order.world, shape)?;
        let bounds = region.shape.bounds();
        self.check_volume(bounds.volume())?;
        let origin = order.origin.unwrap_or_else(|| bounds.min());
        if !is_near(origin) {
            return Err(Refused::Wrong("origin", "it is too far away".to_owned()));
        }
        let mask = order.mask.as_deref();
        let mask = mask.map(|mask| read_mask(mask, &context)).transpose()?;
        let limits = self.default_limits();
        let clipboard = Arc::new(Clipboard::new(bounds, origin));
        let copy = Copy {
            clipboard: Arc::clone(&clipboard),
            shape: Arc::clone(&region.shape),
            mask: mask.map(|mask| mask.into_mask(&context.states)),
            air: air(&context.states).map_err(|_| Refused::Failed("there is no air".to_owned()))?,
            cut: None,
            copies: None,
            biomes: order.biomes,
            entities: order.entities.then(|| limits.get(Limit::Entities)),
            room: self.state.room_for_copies(),
            max_block_entities: limits.get(Limit::BlockEntities),
            shared: Arc::clone(&context.shared),
        };
        let (operation, entities) = copy.into_operation();
        let edit = ForeignEdit {
            edit: new_edit(region, operation, entities),
            keeping: None,
            player: None,
            protected_for: None,
            payer: None,
            told: None,
            is_cut: false,
        };
        let copying = Copying {
            name: order.name,
            clipboard,
            limits,
        };
        Ok((edit, copying))
    }

    /// What the texts of an edit refer to. A plugin holds nothing and stands nowhere: its area is
    /// what is selected, and distances count from the lowest corner of that. It may use all blocks,
    /// for permissions are not asked.
    pub(super) fn context(
        &self,
        world: &str,
        area: Arc<dyn Shape>,
        clipboard: Option<&HeldClipboard>,
    ) -> Context {
        let Tables { states, biomes, .. } = self.tables;
        let bounds = area.bounds();
        let mut context = Context::new(Arc::clone(states), Arc::clone(biomes), bounds, self.seed);
        context.entity_types = Arc::clone(&self.tables.entity_types);
        context.colors = self.state.colors();
        context.foreign = self.state.others(world);
        context.has_fixed_noise = self.state.settings().patterns.fixed_noise;
        if let Some(id) = self.bound.player {
            context.allows_data = self.host.has(Sender::Player(id), DATA);
        }
        context.origin = Some(bounds.min());
        let tile = clipboard.map(|held| held.tile(states, Filter::default()));
        context.captured.clipboard = tile.map(Arc::from);
        context.captured.selection = Some(Arc::clone(&area));
        context.selection = Some(area);
        context
    }
}

/// What an edit does: where, to blocks and to entities.
pub(super) type Change = (Region, Operation, Option<Box<dyn EntityOperation>>);

/// An edit without a limit that generates no chunks.
pub(super) fn new_edit(
    region: Region,
    operation: Operation,
    entities: Option<Box<dyn EntityOperation>>,
) -> NewEdit {
    NewEdit {
        operation,
        entities,
        limit: None,
        generate: false,
        outside: region.outside,
        urgency: Urgency::Bulk,
        is_quiet: false,
        drops: false,
        updates: None,
        recording: None,
        tell: None,
        then: None,
        kept_out: KeptOut::default(),
        world: region.world,
    }
}

/// The clipboard of an order as it lies in the world, with at most so many entities.
pub(crate) fn turned(
    order: &Pasting,
    held: &HeldClipboard,
    most: u64,
) -> Result<HeldClipboard, Refused> {
    if !is_near(order.at) {
        return Err(Refused::Wrong("at", "it is too far away".to_owned()));
    }
    if !order.turn.is_finite() {
        return Err(Refused::Wrong("turn", "it is no angle".to_owned()));
    }
    let count = held.clipboard.content().map_or(0, Content::entity_count);
    if order.entities && count > most {
        let what = format!("{count} entities are more than the {most} an edit may create");
        return Err(Refused::Limit(what, Some(most)));
    }
    let flip = order.flip.map_or(Turn::IDENTITY, Turn::mirror);
    Ok(held.turned(flip).turned(Pose::around(Axis::Y, order.turn)))
}

/// The sections of an order with their blocks, and the box around them.
pub(crate) fn read_sections(
    sections: Vec<Placed>,
    states: &StateTable,
) -> Result<(BlockBox, Vec<(SectionPos, Section)>), Refused> {
    let wrong = |what: &str| Refused::Wrong("sections", what.to_owned());
    let sections = blocks_of(sections, states)?;
    if !sections.iter().all(|(at, _)| {
        is_near(BlockPos::new(
            at.x.saturating_mul(16),
            at.y.saturating_mul(16),
            at.z.saturating_mul(16),
        ))
    }) {
        return Err(wrong("one is too far away"));
    }
    let mut places = HashSet::new();
    if !sections
        .iter()
        .all(|&(at, _)| places.insert((at.x, at.y, at.z)))
    {
        return Err(wrong("one is there twice"));
    }
    let boxes = sections.iter().map(|(at, _)| at.bounds());
    let all = boxes.reduce(|all, one| all.union(&one));
    let all = all.ok_or_else(|| wrong("there is none"))?;
    Ok((all, sections))
}

/// Whether a place is within the reach of worlds, so that nobody has to fear for their numbers.
pub(super) fn is_near(BlockPos { x, y, z }: BlockPos) -> bool {
    [x, y, z].iter().all(|n| n.unsigned_abs() <= 30_000_000)
}

/// The blocks of an area.
pub fn shape_of(world: &str, area: Area) -> Result<Arc<dyn Shape>, Refused> {
    let mut selections = Selections::default();
    select(&mut selections, world, area);
    selections.shape(world).map_err(Refused::BadArea)
}

pub(super) fn read_pattern(text: &str, context: &Context) -> Result<Box<dyn Pattern>, Refused> {
    read(TextKind::Pattern, text, context, pattern::parse)
}

pub(super) fn read_mask(text: &str, context: &Context) -> Result<MaskPlan, Refused> {
    read(TextKind::Mask, text, context, mask::parse_plan)
}

fn read<T>(
    kind: TextKind,
    text: &str,
    context: &Context,
    parse: fn(&str, &Context) -> Result<T, ParseError>,
) -> Result<T, Refused> {
    for held in Held::named_in(text) {
        let blocks = &context.captured.blocks;
        blocks.look_up(held, || Err(NoBlock::NoPlayer));
    }
    let chars = |bytes: usize| {
        let before = text.char_indices().take_while(|&(at, _)| at < bytes);
        before.count()
    };
    parse(text, context).map_err(|error| Refused::Unreadable {
        kind,
        at: chars(error.at.start)..chars(error.at.end),
        what: error.kind.text().into(),
    })
}
