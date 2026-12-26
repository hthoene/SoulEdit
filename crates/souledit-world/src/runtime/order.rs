//! What is ordered: an edit, or a job that finds out which edit it is.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Acquire, Ordering::Release};

use souledit_core::engine::{
    Allowed, Forbidden, Payment, Progress, RecordError, Recorder, SessionId, Summary, Updates,
    Urgency,
};
use souledit_core::op::{EntityOperation, Operation};
use soulkit_server::sdk::WorldHandle;

use soulkit::command::Sender;

/// An edit of a session, started when the earlier ones are over.
#[derive(Debug)]
pub struct Order {
    /// Who gives it.
    pub session: SessionId,
    /// What to do.
    pub work: Work,
    /// Who hears of it.
    pub listener: Box<dyn Listener>,
}

/// Names one order, to cancel it and nothing else. Make one for each and hand it in with
/// [`Edits::submit_as`](super::Edits::submit_as). Clones name the same order.
#[derive(Clone, Debug, Default)]
pub struct Handle(Arc<AtomicBool>);

impl Handle {
    /// For an order that nobody has handed in.
    pub fn new() -> Self {
        Self::default()
    }

    /// From now on the order does not begin any more, wherever it is.
    pub(super) fn cancel(&self) {
        self.0.store(true, Release);
    }

    pub(super) fn is_cancelled(&self) -> bool {
        self.0.load(Acquire)
    }

    /// Whether both name the same order.
    pub(super) fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What to do when an order's turn has come.
pub enum Work {
    /// This edit.
    Ready(Box<Start>),
    /// The edit that a background job answers, or none.
    Prepare(Prepare),
}

/// Finds out in the background which edit to start. For work that depends on the edits before,
/// such as an undo.
pub type Prepare = Box<dyn FnOnce() -> Result<Option<Start>, RecordError> + Send>;

/// An edit of a world.
#[derive(Debug)]
pub struct Start {
    /// Whose edit it is.
    pub whose: Sender,
    /// The world.
    pub world: WorldHandle,
    /// Whether somebody waits for it.
    pub urgency: Urgency,
    /// What it does.
    pub operation: Operation,
    /// What it does to entities.
    pub entities: Option<Box<dyn EntityOperation>>,
    /// The most blocks it may change.
    pub limit: Option<u64>,
    /// Whether chunks that never were are generated.
    pub generate: bool,
    /// Where it may change something; everywhere without one.
    pub allowed: Option<Box<dyn Allowed>>,
    /// The blocks it may not place; what else it does goes on without them.
    pub forbidden: Option<Arc<Forbidden>>,
    /// The player for whom the blocks it replaces drop.
    pub breaker: Option<u128>,
    /// How it pays for its blocks; without one they cost nothing.
    pub payment: Option<Payment>,
    /// Which blocks get the updates of the game once all of them are there; without this none do.
    pub updates: Option<Updates>,
    /// Who keeps the old content.
    pub recorder: Option<Box<dyn Recorder>>,
}

/// Hears of an edit. Called from any thread, never with a lock held.
pub trait Listener: fmt::Debug + Send {
    /// Once a second, as soon as the edit takes longer than two. So many edits of the session
    /// wait behind it.
    fn progress(&mut self, progress: &Progress, waiting: usize);

    /// The edit is over.
    fn finished(&mut self, summary: &Summary);
}

impl fmt::Debug for Work {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ready(start) => f.debug_tuple("Ready").field(start).finish(),
            Self::Prepare(_) => f.write_str("Prepare"),
        }
    }
}
