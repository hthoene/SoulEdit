//! An edit from its order to its result.

use std::fmt;
use std::sync::Arc;

use super::{Allowed, Forbidden, Payment, RecordError, Recorder, Unpaid, Updates, Urgency};
use crate::common::shared;
use crate::op::{EntityOperation, Operation};
use crate::world::WorldError;

/// Who gives edits: a player, the console or another source. [`Sessions`](super::Sessions) lets
/// one edit of each run at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SessionId(pub u128);

/// An edit of one engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EditId(pub(super) u64);

/// An order to change the world.
#[derive(Debug)]
pub struct Edit {
    /// Who gave it.
    pub session: SessionId,
    /// Whether somebody waits for it.
    pub urgency: Urgency,
    /// What it does.
    pub operation: Operation,
    /// What it does to entities.
    pub entities: Option<Box<dyn EntityOperation>>,
    /// The most blocks it may change; it ends at exactly this number.
    pub limit: Option<u64>,
    /// Whether chunks that never were are generated. Without that they are left out.
    pub generate: bool,
    /// Where it may change something; everywhere without one.
    pub allowed: Option<Box<dyn Allowed>>,
    /// The blocks it may not place; what else it does goes on without them.
    pub forbidden: Option<Arc<Forbidden>>,
    /// The player as whose work the blocks it replaces drop; without one nothing drops.
    pub breaker: Option<u128>,
    /// How it pays for its blocks; without one they cost nothing.
    pub payment: Option<Payment>,
    /// Which blocks get the updates of the game once all of them are there; without this none do.
    /// With [`Updates::Light`] the edit does nothing else.
    pub updates: Option<Updates>,
    /// Who keeps the old content. Without one the edit cannot be taken back.
    pub recorder: Option<Box<dyn Recorder>>,
}

/// What became of an edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// How it ended.
    pub end: End,
    /// Blocks it changed.
    pub changed: u64,
    /// Blocks that got all their updates, or chunks whose light is computed anew.
    pub updated: u64,
    /// Entities it removed or added.
    pub entities: u64,
    /// Positions and entities it left out because they may not be changed.
    pub left_out: u64,
    /// Chunks it left out because they never were generated or could not be loaded.
    pub not_loaded: u64,
    /// The blocks it has left out because something was missing to pay for them or because it may
    /// not place them.
    pub unpaid: Unpaid,
    /// The time from its start.
    pub took_ns: u64,
}

/// How an edit ended. What was written before stays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// Complete.
    Done,
    /// Somebody cancelled it.
    Cancelled,
    /// It changed as many blocks as it may.
    LimitReached,
    /// The server or the plugin stops.
    Stopped,
    /// Something went wrong.
    Failed(Failure),
}

/// Why an edit could not go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The world could not be read or written.
    World(WorldError),
    /// The old content could not be kept, so the world was not changed any further.
    Record(RecordError),
    /// A formula in a mask or pattern could not go on.
    Formula(shared::Mistake),
    /// The clipboard could not be read from disk; the reason.
    Clipboard(String),
    /// The builds of a pattern could not be read or are too large; what a player is told.
    Builds(Box<shared::Message>),
    /// A pattern or mask of another plugin could not go on.
    Foreign(shared::Fault),
    /// The operation panicked, which is a bug in it.
    Panicked,
}

/// An edit that is over.
#[derive(Debug)]
pub struct Finished {
    /// The edit.
    pub id: EditId,
    /// Who gave it.
    pub session: SessionId,
    /// What became of it.
    pub summary: Summary,
}

/// How far a running edit is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// The edit.
    pub id: EditId,
    /// Who gave it.
    pub session: SessionId,
    /// Whether it only looks at the world so far. The chunks are then those it has read.
    pub is_reading: bool,
    /// Whether the blocks are written and get their updates. The chunks then count twice, once for
    /// each kind of update.
    pub is_updating: bool,
    /// Whether it only has the light of its chunks computed anew.
    pub is_relighting: bool,
    /// Blocks changed so far.
    pub changed: u64,
    /// Chunks done.
    pub done: u64,
    /// Chunks it covers.
    pub chunks: u64,
    /// The time since its start.
    pub running_ns: u64,
}

impl From<&shared::Failure> for Failure {
    fn from(failure: &shared::Failure) -> Self {
        match failure {
            shared::Failure::Formula(mistake) => Self::Formula(mistake.clone()),
            shared::Failure::Clipboard(reason) => Self::Clipboard(reason.clone()),
            shared::Failure::Builds(what) => Self::Builds(what.clone()),
            shared::Failure::Foreign(fault) => Self::Foreign(fault.clone()),
            shared::Failure::Backup(reason) => Self::Record(RecordError::Failed(reason.clone())),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::World(error) => write!(f, "the world could not be changed: {error}"),
            Self::Record(error) => write!(f, "the old blocks could not be kept: {error}"),
            Self::Formula(failure) => {
                write!(
                    f,
                    "the formula {} failed: {}",
                    failure.text, failure.what.key
                )
            }
            Self::Clipboard(reason) => write!(f, "the clipboard could not be read: {reason}"),
            Self::Builds(what) => write!(f, "the builds could not be placed: {:?}", what.content),
            Self::Foreign(shared::Fault { plugin, what }) => {
                write!(f, "the plugin {plugin} could not go on: {what:?}")
            }
            Self::Panicked => f.write_str("the operation panicked"),
        }
    }
}

impl std::error::Error for Failure {}
