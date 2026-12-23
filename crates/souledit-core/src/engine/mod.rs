//! The edit engine: brings operations into the world without holding up ticks.

use crate::common::pos::ChunkPos;

/// What the engine needs from its surroundings to work in the background. One per world. The
/// engine takes it as a type parameter, so there is no indirect call and [`PIECE`](Self::PIECE) is
/// known at compile time.
pub trait Executor {
    /// How much one job computes.
    const PIECE: Piece;

    /// How many jobs run at the same time, at least 1.
    fn workers(&self) -> usize;

    /// Runs a job in the background, urgent ones first, others in the order they came.
    fn run(&self, urgency: Urgency, job: impl FnOnce() + Send + 'static);

    /// Asks the server to load a chunk without waiting. The answer comes to the engine on the
    /// world's thread, also when the chunk cannot be loaded.
    fn request_chunk(&self, chunk: ChunkPos);

    /// The time in nanoseconds since some fixed moment.
    fn now_ns(&self) -> u64;
}

/// How much one background job computes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// A chunk column, where jobs may take their time.
    Column,
    /// A section, where every job holds up others.
    Section,
}

/// Which edits go first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    /// Brushes and tools: somebody watches.
    Interactive,
    /// All others.
    Bulk,
}
