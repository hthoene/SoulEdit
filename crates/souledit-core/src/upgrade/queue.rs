//! Records and chunks that several workers upgrade side by side.

use std::collections::VecDeque;
use std::fmt::Debug;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{Origin, RecordKind, Upgraders};
use crate::common::nbt::EncodedCompound;
use crate::common::state::DataVersion;

/// Something old that a worker upgrades on its own.
pub(crate) trait Job: Debug + Send + 'static {
    /// What becomes of it.
    type Done: Debug + Send + 'static;
    /// As many are on their way at most, so that little is held twice.
    const ON_THE_WAY: usize;
    /// A worker takes so many at once, or as many as have [`BYTES_AT_ONCE`] together.
    const AT_ONCE: usize;

    /// The bytes that are upgraded, of which there may be `most` at a time.
    fn bytes(&self, most: usize) -> usize;

    /// Upgrades it if it has at most so many bytes.
    fn run(&self, origin: &Origin, most: usize) -> Self::Done;

    /// What becomes of it if the worker is lost.
    fn lost(&self) -> Self::Done;
}

/// A worker takes no more bytes at once unless a single job has them.
const BYTES_AT_ONCE: usize = 1 << 14;

/// A record with the number its owner knows it by.
#[derive(Debug)]
pub(crate) struct Record {
    pub kind: RecordKind,
    pub number: usize,
    /// The version of the data if it is another one than that of the rest.
    pub version: Option<DataVersion>,
    pub data: EncodedCompound,
}

impl Job for Record {
    /// Without data if it cannot be upgraded.
    type Done = (RecordKind, usize, Option<EncodedCompound>);
    const ON_THE_WAY: usize = 512;
    const AT_ONCE: usize = 16;

    fn bytes(&self, most: usize) -> usize {
        // What is too large is only passed on.
        let length = self.data.as_bytes().len();
        if length > most { 0 } else { length }
    }

    fn run(&self, origin: &Origin, most: usize) -> Self::Done {
        let fits = self.data.as_bytes().len() <= most;
        let own = self.version.map(|version| origin.with_version(version));
        let origin = own.as_ref().unwrap_or(origin);
        let upgraded = fits.then(|| origin.record(self.kind, &self.data));
        (self.kind, self.number, upgraded.flatten())
    }

    fn lost(&self) -> Self::Done {
        (self.kind, self.number, None)
    }
}

/// Upgrades records or chunks. Whoever puts them in takes part in the work. When it is dropped, the
/// others stop after what they are at.
#[derive(Debug)]
pub(crate) struct Queue<J: Job> {
    shared: Arc<Shared<J>>,
    upgraders: Upgraders,
    /// Jobs that were put in and not taken out yet.
    on_the_way: usize,
}

#[derive(Debug)]
struct Shared<J: Job> {
    origin: Origin,
    room: Arc<super::UpgradeRoom>,
    state: Mutex<State<J>>,
}

#[derive(Debug)]
struct State<J: Job> {
    waiting: VecDeque<J>,
    done: Vec<J::Done>,
    helpers: usize,
}

/// Some jobs that a worker is at. Whatever happens to the worker, all of them count as done
/// afterwards.
struct Batch<'a, J: Job> {
    shared: &'a Shared<J>,
    jobs: VecDeque<J>,
    done: Vec<J::Done>,
    bytes: usize,
}

impl<J: Job> Queue<J> {
    pub fn new(origin: Origin, upgraders: Upgraders) -> Self {
        Self {
            shared: Arc::new(Shared {
                origin,
                room: Arc::clone(&upgraders.room),
                state: Mutex::new(State {
                    waiting: VecDeque::new(),
                    done: Vec::new(),
                    helpers: 0,
                }),
            }),
            upgraders,
            on_the_way: 0,
        }
    }

    /// Puts in jobs from `next` as long as there is room, works on a few and answers those that are
    /// done, in any order. An empty answer does not mean that there is nothing left.
    pub fn step(&mut self, next: impl FnMut() -> Option<J>) -> Vec<J::Done> {
        let more = std::iter::from_fn(next).take(J::ON_THE_WAY - self.on_the_way);
        // What it takes to make them must not keep the others waiting.
        let more: Vec<_> = more.collect();
        self.on_the_way += more.len();
        let mut state = self.shared.state();
        state.waiting.extend(more);
        // One batch is for this worker.
        let batches = state.waiting.len().div_ceil(J::AT_ONCE).saturating_sub(1);
        let helpers = self.helpers().min(batches);
        let missing = helpers.saturating_sub(state.helpers);
        state.helpers += missing;
        drop(state);
        for _ in 0..missing {
            let shared = Arc::clone(&self.shared);
            self.upgraders.by.help(Box::new(move || shared.help()));
        }
        let has_worked = self.shared.work();
        let done = std::mem::take(&mut self.shared.state().done);
        if !has_worked && done.is_empty() && self.on_the_way > 0 {
            // The others have the rest, or the room for it.
            self.upgraders.by.rest();
        }
        self.on_the_way -= done.len();
        done
    }

    fn helpers(&self) -> usize {
        let workers = self.upgraders.workers.saturating_sub(1);
        workers.min(self.upgraders.by.helpers())
    }
}

impl<J: Job> Drop for Queue<J> {
    fn drop(&mut self) {
        self.shared.state().waiting.clear();
    }
}

impl<J: Job> Shared<J> {
    fn state(&self) -> MutexGuard<'_, State<J>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Works on some jobs as a helper; `false` if it is not needed now.
    fn help(&self) -> bool {
        let has_worked = self.work();
        if !has_worked {
            self.state().helpers -= 1;
        }
        has_worked
    }

    /// Does the next few jobs. `false` if there are none, or if the server has no room for them
    /// now.
    fn work(&self) -> bool {
        let Some(mut batch) = self.next() else {
            return false;
        };
        let most = self.room.most_record();
        while let Some(job) = batch.jobs.front() {
            let done = job.run(&self.origin, most);
            batch.done.push(done);
            batch.jobs.pop_front();
        }
        true
    }

    fn next(&self) -> Option<Batch<'_, J>> {
        let mut state = self.state();
        let most = self.room.most_record();
        let (mut count, mut bytes) = (0, 0);
        for job in state.waiting.iter().take(J::AT_ONCE) {
            let length = job.bytes(most);
            if count > 0 && bytes + length > BYTES_AT_ONCE.min(most) {
                break;
            }
            count += 1;
            bytes += length;
        }
        if count == 0 || !self.room.take(bytes) {
            return None;
        }
        Some(Batch {
            shared: self,
            jobs: state.waiting.drain(..count).collect(),
            done: Vec::with_capacity(count),
            bytes,
        })
    }
}

impl<J: Job> Drop for Batch<'_, J> {
    fn drop(&mut self) {
        self.shared.room.give(self.bytes);
        let mut state = self.shared.state();
        state.done.append(&mut self.done);
        state.done.extend(self.jobs.iter().map(J::lost));
    }
}
