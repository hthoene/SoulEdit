//! Records that several workers upgrade side by side.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{Origin, RecordKind, Upgraders};
use crate::common::nbt::EncodedCompound;

/// As many records are on their way at most, so that little is held twice.
const ON_THE_WAY: usize = 512;
/// A worker takes so many records at once, or as many as have so many bytes together.
const AT_ONCE: usize = 16;
const BYTES_AT_ONCE: usize = 1 << 14;

/// A record with the number its owner knows it by.
#[derive(Debug)]
pub(crate) struct Record {
    pub kind: RecordKind,
    pub number: usize,
    pub data: EncodedCompound,
}

/// Upgrades records. Whoever puts them in takes part in the work. When it is dropped, the others
/// stop after the records they are at.
#[derive(Debug)]
pub(crate) struct Queue {
    shared: Arc<Shared>,
    upgraders: Upgraders,
    /// Records that were put in and not taken out yet.
    on_the_way: usize,
}

#[derive(Debug)]
struct Shared {
    origin: Origin,
    room: Arc<super::UpgradeRoom>,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    waiting: VecDeque<Record>,
    /// Those that are done. Without data if they cannot be upgraded.
    done: Vec<(RecordKind, usize, Option<EncodedCompound>)>,
    helpers: usize,
}

/// Some records that a worker is at. Whatever happens to the worker, all of them count as done
/// afterwards.
struct Batch<'a> {
    shared: &'a Shared,
    records: VecDeque<Record>,
    done: Vec<(RecordKind, usize, Option<EncodedCompound>)>,
    bytes: usize,
}

impl Queue {
    pub fn new(origin: Origin, upgraders: Upgraders) -> Self {
        Self {
            shared: Arc::new(Shared {
                origin,
                room: Arc::clone(&upgraders.room),
                state: Mutex::default(),
            }),
            upgraders,
            on_the_way: 0,
        }
    }

    /// Puts in records from `next` as long as there is room, works on a few and answers those that
    /// are done, in any order. An empty answer does not mean that there is nothing left.
    pub fn step(
        &mut self,
        next: impl FnMut() -> Option<Record>,
    ) -> Vec<(RecordKind, usize, Option<EncodedCompound>)> {
        let more = std::iter::from_fn(next).take(ON_THE_WAY - self.on_the_way);
        let mut state = self.shared.state();
        let before = state.waiting.len();
        state.waiting.extend(more);
        self.on_the_way += state.waiting.len() - before;
        // One batch is for this worker.
        let batches = state.waiting.len().div_ceil(AT_ONCE).saturating_sub(1);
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

impl Drop for Queue {
    fn drop(&mut self) {
        self.shared.state().waiting.clear();
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Works on some records as a helper; `false` if it is not needed now.
    fn help(&self) -> bool {
        let has_worked = self.work();
        if !has_worked {
            self.state().helpers -= 1;
        }
        has_worked
    }

    /// Upgrades the next few records. `false` if there are none, or if the server has no room for
    /// them now.
    fn work(&self) -> bool {
        let Some(mut batch) = self.next() else {
            return false;
        };
        let most = self.room.most_record();
        while let Some(record) = batch.records.front() {
            let fits = record.data.as_bytes().len() <= most;
            let upgraded = fits.then(|| self.origin.record(record.kind, &record.data));
            batch
                .done
                .push((record.kind, record.number, upgraded.flatten()));
            batch.records.pop_front();
        }
        true
    }

    fn next(&self) -> Option<Batch<'_>> {
        let mut state = self.state();
        let most = self.room.most_record();
        let (mut count, mut bytes) = (0, 0);
        for record in state.waiting.iter().take(AT_ONCE) {
            // What is too large is only passed on.
            let length = record.data.as_bytes().len();
            let length = if length > most { 0 } else { length };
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
            records: state.waiting.drain(..count).collect(),
            done: Vec::with_capacity(count),
            bytes,
        })
    }
}

impl Drop for Batch<'_> {
    fn drop(&mut self) {
        self.shared.room.give(self.bytes);
        let mut state = self.shared.state();
        state.done.append(&mut self.done);
        let left = self.records.drain(..);
        state
            .done
            .extend(left.map(|record| (record.kind, record.number, None)));
    }
}
