//! Work in the background: urgent jobs first, and always a worker free for them.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use soulshale_plugin::{error, scheduler};

type Job = Box<dyn FnOnce() + Send>;

/// The background workers. Clones share them.
#[derive(Clone)]
pub struct Background(Arc<Shared>);

struct Shared {
    workers: usize,
    started: Instant,
    queue: Mutex<Queue>,
}

#[derive(Default)]
struct Queue {
    urgent: VecDeque<Job>,
    others: VecDeque<Job>,
    /// Workers at work, and how many of them have a job that is not urgent.
    busy: usize,
    busy_with_others: usize,
}

impl Background {
    /// So many workers; they cost nothing without work.
    pub fn new(workers: usize) -> Self {
        Self(Arc::new(Shared {
            workers: workers.max(1),
            started: Instant::now(),
            queue: Mutex::default(),
        }))
    }

    /// The number of workers.
    pub fn workers(&self) -> usize {
        self.0.workers
    }

    /// Nanoseconds since the start.
    pub fn now_ns(&self) -> u64 {
        u64::try_from(self.0.started.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    /// Runs a job as soon as a worker is free, urgent ones before all others.
    pub fn run(&self, urgent: bool, job: impl FnOnce() + Send + 'static) {
        let mut queue = self.queue();
        if urgent {
            queue.urgent.push_back(Box::new(job));
        } else {
            queue.others.push_back(Box::new(job));
        }
        let start = queue.busy < self.0.workers && queue.has_work(self.0.workers);
        if start {
            queue.busy += 1;
        }
        drop(queue);
        if start {
            self.start_worker();
        }
    }

    fn start_worker(&self) {
        let this = self.clone();
        if let Err(e) = scheduler::run_async(move || this.work()) {
            self.queue().busy -= 1;
            error!("background work does not start: {e}");
        }
    }

    /// A worker: runs jobs until there are none, or as many as one call may.
    fn work(&self) {
        for _ in 0..super::JOBS_PER_CALL {
            let mut queue = self.queue();
            let Some((job, urgent)) = queue.take(self.0.workers) else {
                queue.busy -= 1;
                return;
            };
            drop(queue);
            job();
            if !urgent {
                self.queue().busy_with_others -= 1;
            }
        }
        self.start_worker();
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.0.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Queue {
    /// With several workers one never takes a job that is not urgent.
    fn others_allowed(&self, workers: usize) -> bool {
        self.busy_with_others < workers.saturating_sub(1).max(1)
    }

    fn has_work(&self, workers: usize) -> bool {
        !self.urgent.is_empty() || !self.others.is_empty() && self.others_allowed(workers)
    }

    fn take(&mut self, workers: usize) -> Option<(Job, bool)> {
        if let Some(job) = self.urgent.pop_front() {
            return Some((job, true));
        }
        if !self.others_allowed(workers) {
            return None;
        }
        let job = self.others.pop_front()?;
        self.busy_with_others += 1;
        Some((job, false))
    }
}

impl fmt::Debug for Background {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Background")
            .field("workers", &self.0.workers)
            .finish_non_exhaustive()
    }
}
