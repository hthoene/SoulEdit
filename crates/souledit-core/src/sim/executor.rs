//! Background work that runs when the test says so.

use std::cell::RefCell;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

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

/// Does a piece and answers whether there are more.
type Job = Box<dyn FnMut() -> bool + Send>;

struct State {
    rng: Rng,
    jobs: Vec<(Urgency, Job)>,
    pieces: u64,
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
                pieces: 0,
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
        let job = state.jobs.remove(at);
        // The job may add jobs.
        drop(state);
        self.work(at, job);
        true
    }

    /// Does a job, or only a piece of it if they are small.
    fn work(&self, at: usize, (urgency, mut job): (Urgency, Job)) {
        loop {
            let has_more = job();
            let mut state = self.state.borrow_mut();
            state.pieces += 1;
            if !has_more {
                return;
            }
            if SMALL_PIECES {
                let at = at.min(state.jobs.len());
                return state.jobs.insert(at, (urgency, job));
            }
        }
    }

    /// The number of pieces done so far.
    pub fn pieces(&self) -> u64 {
        self.state.borrow().pieces
    }

    /// Runs jobs until there are none, also those they add.
    pub fn run_all(&self) {
        while self.run_one() {}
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
        let mut job = Some(job);
        self.run_pieces(urgency, move |_| {
            if let Some(job) = job.take() {
                job();
            }
            false
        });
    }

    fn run_pieces(&self, urgency: Urgency, mut job: impl FnMut(u64) -> bool + Send + 'static) {
        // In small pieces, a section with a formula comes in rows of blocks, as if it were slow.
        let took_ns = if SMALL_PIECES { u64::MAX } else { 0 };
        let job = Box::new(move || job(took_ns));
        self.state.borrow_mut().jobs.push((urgency, job));
    }

    fn help(&self) -> bool {
        let mut state = self.state.borrow_mut();
        let urgent = |(urgency, _): &(Urgency, Job)| *urgency == Urgency::Interactive;
        if !SMALL_PIECES || state.jobs.is_empty() {
            return false;
        }
        let at = state.jobs.iter().position(urgent).unwrap_or(0);
        let job = state.jobs.remove(at);
        drop(state);
        self.work(at, job);
        true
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
