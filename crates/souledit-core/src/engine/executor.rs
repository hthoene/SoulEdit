//! What the engine needs from its surroundings.

/// What the engine needs to work in the background. The engine takes it as a type parameter, so
/// there is no indirect call and [`PIECE`](Self::PIECE) is known at compile time.
pub trait Executor {
    /// How much one job computes.
    const PIECE: Piece;

    /// How many jobs run at the same time, at least 1.
    fn workers(&self) -> usize;

    /// Runs a job in the background, urgent ones first, others in the order they came.
    fn run(&self, urgency: Urgency, job: impl FnOnce() + Send + 'static);

    /// Runs a job that comes in pieces: `job` does the next one and answers whether there are more.
    /// It gets the nanoseconds that the last piece took, or 0 if nobody counts.
    fn run_pieces(&self, urgency: Urgency, mut job: impl FnMut(u64) -> bool + Send + 'static) {
        self.run(urgency, move || while job(0) {});
    }

    /// With [`Piece::Section`], where no job runs while the engine works: does a part of a job that
    /// waits, urgent ones first, on this thread, and answers whether there was one.
    fn help(&self) -> bool {
        false
    }

    /// The time in nanoseconds since some fixed moment.
    fn now_ns(&self) -> u64;
}

/// How much one background job computes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// A chunk column, where jobs may take their time.
    Column,
    /// A section or less, where every job holds up the worlds.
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
