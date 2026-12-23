//! Background work that runs when the test says so.

use std::cell::RefCell;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::common::pos::ChunkPos;
use crate::common::testing::Rng;
use crate::engine::{Executor, Piece, Urgency};

/// A clock that only moves when it is told to. Copies show the same time.
#[derive(Clone, Debug, Default)]
pub struct SimClock(Arc<AtomicU64>);

/// Keeps jobs until the test runs them. With several workers they finish in random order, as in
/// reality, but the same for the same seed.
pub struct SimExecutor<const SMALL_PIECES: bool = false> {
    workers: usize,
    clock: SimClock,
    state: RefCell<State>,
}

struct State {
    rng: Rng,
    jobs: Vec<(Urgency, Box<dyn FnOnce() + Send>)>,
    requested: Vec<ChunkPos>,
}

impl SimClock {
    /// The time in nanoseconds.
    pub fn now_ns(&self) -> u64 {
        self.0.load(Relaxed)
    }

    /// Moves on.
    pub fn advance_ns(&self, by: u64) {
        self.0.fetch_add(by, Relaxed);
    }
}

impl<const SMALL_PIECES: bool> SimExecutor<SMALL_PIECES> {
    /// An executor whose jobs end in an order that depends on `seed`.
    pub const fn new(workers: usize, clock: SimClock, seed: u64) -> Self {
        Self {
            workers,
            clock,
            state: RefCell::new(State {
                rng: Rng::new(seed),
                jobs: Vec::new(),
                requested: Vec::new(),
            }),
        }
    }

    /// Runs one of the jobs that the workers would have at hand. Answers whether there was one.
    pub fn run_one(&self) -> bool {
        let mut state = self.state.borrow_mut();
        state.jobs.sort_by_key(|(urgency, _)| *urgency);
        let started = u32::try_from(state.jobs.len().min(self.workers)).unwrap_or(1);
        if started == 0 {
            return false;
        }
        let at = state.rng.below(started) as usize;
        let (_, job) = state.jobs.remove(at);
        // The job may add jobs.
        drop(state);
        job();
        true
    }

    /// Runs jobs until there are none, also those they add.
    pub fn run_all(&self) {
        while self.run_one() {}
    }

    /// The chunks requested since the last call, in order.
    pub fn take_requests(&self) -> Vec<ChunkPos> {
        std::mem::take(&mut self.state.borrow_mut().requested)
    }
}

impl<const SMALL_PIECES: bool> Executor for SimExecutor<SMALL_PIECES> {
    const PIECE: Piece = if SMALL_PIECES {
        Piece::Section
    } else {
        Piece::Column
    };

    fn workers(&self) -> usize {
        self.workers
    }

    fn run(&self, urgency: Urgency, job: impl FnOnce() + Send + 'static) {
        self.state.borrow_mut().jobs.push((urgency, Box::new(job)));
    }

    fn request_chunk(&self, chunk: ChunkPos) {
        self.state.borrow_mut().requested.push(chunk);
    }

    fn now_ns(&self) -> u64 {
        self.clock.now_ns()
    }
}

impl<const SMALL_PIECES: bool> fmt::Debug for SimExecutor<SMALL_PIECES> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SimExecutor")
            .field("workers", &self.workers)
            .field("clock", &self.clock)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn urgent_jobs_run_first_and_jobs_can_add_jobs() {
        let executor: SimExecutor = SimExecutor::new(1, SimClock::default(), 0);
        let order = Arc::new(Mutex::new(Vec::new()));
        for (urgency, name) in [
            (Urgency::Bulk, "bulk 1"),
            (Urgency::Bulk, "bulk 2"),
            (Urgency::Interactive, "brush"),
        ] {
            let order = Arc::clone(&order);
            executor.run(urgency, move || order.lock().unwrap().push(name));
        }
        executor.run_all();
        assert_eq!(*order.lock().unwrap(), ["brush", "bulk 1", "bulk 2"]);
    }
}
