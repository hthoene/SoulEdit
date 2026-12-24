//! From the request of a plugin to the edit that a command would give.

use std::ops::Range;
use std::sync::Arc;

use souledit_core::common::context::{Context, Held, NoBlock};
use souledit_core::common::pos::BlockPos;
use souledit_core::common::shape::Shape;
use souledit_core::common::tables::Tables;
use souledit_core::engine::{Recorder, Urgency};
use souledit_core::history::{self, EditInfo, HistoryError, KeepLimits};
use souledit_core::mask::{self, MaskPlan};
use souledit_core::op::{Fill, Operation};
use souledit_core::parse::ParseError;
use souledit_core::pattern::{self, Pattern};
use soulkit::message::Message;
use soulkit::selection::Area;

use super::Plugin;
use crate::edit::{Region, inside, is_restricted, keep_limits};
use crate::exchange::select;
use crate::global_mask::KeptOut;
use crate::limits::{Limit, UNLIMITED};
use crate::session::{Selections, Sessions, Slot};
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
    /// The most blocks it may change. It never lifts the limit that holds anyway.
    pub limit: Option<u64>,
    /// Who can take it back: without a player the plugin, otherwise the player.
    pub keeper: Option<Keeper>,
    /// Whether the player is told how it went, as after a command; `false` if nothing is said.
    pub tell: Option<bool>,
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
    },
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
    const fn field(self) -> &'static str {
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
    /// The area is none, or lies outside the world: a mistake in the calling plugin.
    BadArea(Message),
    /// The world is not loaded.
    NotLoaded(String),
    /// A pattern or mask cannot be read.
    Unreadable {
        /// Which of the two.
        kind: TextKind,
        /// The faulty bytes of the text; empty where something is missing.
        at: Range<usize>,
        /// What is wrong there.
        what: Message,
    },
    /// The player is not in the game, or has only just come.
    Offline,
    /// The plugin has as many open orders as it may have, which are so many.
    TooMany(usize),
    /// `SoulEdit` is about to stop.
    Stopping,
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
    /// The time in milliseconds since 1970.
    pub time_ms: u64,
    /// Of the random choices of the edit.
    pub seed: u64,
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
    /// The player who has to be allowed to change a block; without one all are changed.
    pub protected_for: Option<u128>,
    /// The player who is told how it went, with [`finished`](crate::edit::finished).
    pub told: Option<u128>,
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

    /// Who records the edit. Touches files unless [`is_open`](Self::is_open).
    pub fn recorder(
        self,
        sessions: &Sessions,
        names: history::Tables,
    ) -> Result<Box<dyn Recorder>, HistoryError> {
        let history = sessions.history(&self.slot)?;
        Ok(Box::new(history.recorder(self.info, names, self.keep)))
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
            ("history", request.keeper == Some(Keeper::Player)),
            ("tell", request.tell == Some(true)),
        ];
        let wrong = needs_player.iter().find(|(_, is_asked)| *is_asked);
        if let (None, Some((field, _))) = (&player, wrong) {
            return Err(Refused::NeedsPlayer(field));
        }
        let Step::Set {
            world,
            area,
            pattern,
            mask,
        } = request.step;
        let noted = match &mask {
            Some(mask) => format!("{}: replace {mask} {pattern}", plugin.id()),
            None => format!("{}: set {pattern}", plugin.id()),
        };
        let (region, operation) = self.set(world, area, &pattern, mask.as_deref())?;

        let settings = self.state.settings();
        let limits = |who: Option<&Arc<Slot>>| {
            let may = |node: &str| who.is_some_and(|slot| self.host.has(slot.sender(), node));
            settings.limits.of(may)
        };
        let most = player.as_ref().map_or(self.max_changed, |slot| {
            let own = slot.with(|session| session.change_limit);
            let groups = limits(Some(slot)).get(Limit::Changes);
            own.map_or(groups, |own| own.min(groups))
        });
        let limit = request.limit.map_or(most, |asked| asked.min(most));

        let default = player.as_ref().map_or(Keeper::Plugin, |_| Keeper::Player);
        let keeper = match request.keeper.unwrap_or(default) {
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
                world: region.world.clone(),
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
                operation,
                entities: None,
                limit: Some(limit).filter(|&limit| limit != UNLIMITED),
                generate: settings.chunks.generate_missing,
                outside: region.outside,
                urgency: Urgency::Bulk,
                is_quiet: false,
                drops: false,
                recording: None,
                tell: None,
                then: None,
                kept_out: KeptOut::default(),
                world: region.world,
            },
            keeping,
            protected_for: protected_for.and(request.player),
            told: request.player.filter(|_| request.tell == Some(true)),
        })
    }

    /// Whether a text can be read, without an area to use it in.
    pub fn check(&self, kind: TextKind, text: &str) -> Result<(), Refused> {
        let place = Area::Cuboid([BlockPos::new(0, 0, 0); 2]);
        let context = self.context(shape_of("", place)?);
        match kind {
            TextKind::Pattern => read_pattern(text, &context).map(drop),
            TextKind::Mask => read_mask(text, &context).map(drop),
        }
    }

    /// The session of a player who is in the game.
    fn player(&self, id: u128) -> Result<Arc<Slot>, Refused> {
        self.state.sessions.present(id).ok_or(Refused::Offline)
    }

    fn set(
        &self,
        world: String,
        area: Area,
        pattern: &str,
        mask: Option<&str>,
    ) -> Result<(Region, Operation), Refused> {
        if self.host.heights(&world).is_none() {
            return Err(Refused::NotLoaded(world));
        }
        let shape = shape_of(&world, area)?;
        let context = self.context(Arc::clone(&shape));
        let region = inside(self.host, world, shape).map_err(Refused::BadArea)?;
        // In the order of `//replace`, so that both make the same random choices.
        let mask = mask.map(|mask| read_mask(mask, &context)).transpose()?;
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: mask.map(|mask| mask.into_mask(&context.states)),
            pattern: read_pattern(pattern, &context)?,
            shared: Arc::clone(&context.shared),
        };
        Ok((region, Operation::Block(Box::new(fill))))
    }

    /// What the texts of an edit refer to. A plugin holds nothing and stands nowhere: its area is
    /// what is selected, and distances count from the lowest corner of that. It may use all blocks,
    /// for permissions are not asked.
    fn context(&self, area: Arc<dyn Shape>) -> Context {
        let Tables { states, biomes, .. } = self.tables;
        let bounds = area.bounds();
        let mut context = Context::new(Arc::clone(states), Arc::clone(biomes), bounds, self.seed);
        context.entity_types = Arc::clone(&self.tables.entity_types);
        context.colors = self.state.colors();
        context.has_fixed_noise = self.state.settings().patterns.fixed_noise;
        context.origin = Some(bounds.min());
        context.captured.selection = Some(Arc::clone(&area));
        context.selection = Some(area);
        context
    }
}

/// The blocks of an area.
fn shape_of(world: &str, area: Area) -> Result<Arc<dyn Shape>, Refused> {
    let mut selections = Selections::default();
    select(&mut selections, world, area);
    selections.shape(world).map_err(Refused::BadArea)
}

fn read_pattern(text: &str, context: &Context) -> Result<Box<dyn Pattern>, Refused> {
    read(TextKind::Pattern, text, context, pattern::parse)
}

fn read_mask(text: &str, context: &Context) -> Result<MaskPlan, Refused> {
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
    parse(text, context).map_err(|error| Refused::Unreadable {
        kind,
        at: error.at,
        what: error.kind.text().into(),
    })
}

impl Refused {
    /// The field of the request that is wrong, if the calling plugin has made a mistake.
    pub const fn wrong_field(&self) -> Option<&'static str> {
        match self {
            Self::NeedsPlayer(field) => Some(field),
            Self::BadArea(_) => Some("area"),
            _ => None,
        }
    }

    /// The field with the text that cannot be read.
    pub const fn unreadable_field(&self) -> Option<&'static str> {
        match self {
            Self::Unreadable { kind, .. } => Some(kind.field()),
            _ => None,
        }
    }
}
