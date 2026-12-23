//! Brushes that meet a larger edit at work: they go before it or right after it, chunk by chunk,
//! instead of waiting until it is through.

use std::collections::BTreeSet;

use super::super::compute::Column;
use super::super::plan::ChunkArea;
use super::super::{EditId, Executor, Urgency};
use super::{Running, Tools};
use crate::common::pos::ChunkPos;
use crate::world::{WorldAccess, WorldError};

/// The new content of a chunk that is not in the world yet.
pub(super) enum Pending<'a> {
    None,
    /// It is on its way, but nobody can look at it now.
    Away,
    Here(&'a Column),
}

/// An urgent edit that started before this one was through with its chunks.
#[derive(Debug)]
pub(super) struct Guest {
    id: EditId,
    /// Chunks that this edit has begun: there the guest comes after it.
    begun: Vec<ChunkPos>,
}

/// How an urgent edit can go before one that has begun.
#[derive(Debug, Default)]
pub(in crate::engine) struct Way {
    /// The chunks in which it comes after the other one all the same.
    begun: Vec<ChunkPos>,
    /// The numbers of those that have to be computed out of turn for that.
    early: BTreeSet<u64>,
}

impl Running {
    /// How `guest`, an urgent edit of these chunks, can go before this one, `None` if it cannot.
    ///
    /// In chunks that nothing was read of it comes first. In those that are begun it comes after
    /// this edit: it sees their new content before the world does, and what it changes is written
    /// right before. So this edit never waits for a guest that waits for it.
    pub fn way_for(&self, guest: &Self, chunks: &[ChunkPos], earlier: &[Self]) -> Option<Way> {
        let mut way = Way::default();
        if !chunks.iter().any(|&chunk| self.holds(chunk)) {
            return Some(way);
        }
        // Nobody knows what a search has seen.
        if self.urgency != Urgency::Bulk || self.end.is_some() || self.search.is_some() {
            return None;
        }
        if self.is_reading_area() {
            // Nothing is computed yet, so the old content can be read once more.
            return Some(way);
        }
        let mut open: Vec<_> = chunks.to_vec();
        open.retain(|&chunk| !self.is_untouched(chunk));
        while let Some(chunk) = open.pop() {
            if way.begun.contains(&chunk) {
                continue;
            }
            let number = self.plan.number(chunk);
            if number.is_some_and(|number| self.is_written(number)) {
                continue;
            }
            way.begun.push(chunk);
            let Some(number) = number.filter(|&n| n < self.chunks && !self.is_begun(n)) else {
                continue;
            };
            if self.in_order.is_some() {
                return None;
            }
            way.early.insert(number);
            let needed = self.plan.needed(chunk).iter();
            for near in needed.filter(|&near| self.is_untouched(near)) {
                if earlier.iter().any(|edit| edit.holds(near)) {
                    return None;
                }
                if chunks.contains(&near) {
                    open.push(near);
                }
            }
        }
        (way.begun.is_empty() || guest.entities.is_none()).then_some(way)
    }

    /// Lets a guest go before this edit.
    pub fn let_pass<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        guest: &mut Self,
        chunks: &[ChunkPos],
        way: Way,
    ) {
        if self.is_reading_area()
            && let Some(area) = self.plan.area
        {
            for chunk in chunks.iter().filter(|&&chunk| area.contains(chunk)) {
                let number = area.number(*chunk);
                let place = usize::try_from(number).ok();
                if let Some(old) = place.and_then(|at| self.area_columns.get_mut(at))
                    && !self.read_again.contains(&number)
                {
                    tools.give_old(old.take());
                    self.read_again.push(number);
                }
            }
        }
        self.wanted.extend(way.early);
        if !way.begun.is_empty() {
            guest.is_guest = true;
            self.guests.push(Guest {
                id: guest.id,
                begun: way.begun,
            });
        }
    }

    /// A guest is over.
    pub fn say_goodbye(&mut self, guest: EditId) {
        self.guests.retain(|other| other.id != guest);
    }

    /// Whether this guest comes after this edit in the chunk.
    pub(super) fn is_host_of(&self, guest: EditId, chunk: ChunkPos) -> bool {
        let mut guests = self.guests.iter().filter(|other| other.id == guest);
        guests.any(|guest| guest.begun.contains(&chunk))
    }

    pub(super) fn has_guest_at(&self, chunk: ChunkPos) -> bool {
        self.guests.iter().any(|guest| guest.begun.contains(&chunk))
    }

    pub(super) const fn is_reading_area(&self) -> bool {
        self.plan.area.is_some() && self.area.is_none()
    }

    /// Whether nothing was read of a chunk, or will be out of turn.
    fn is_untouched(&self, chunk: ChunkPos) -> bool {
        self.plan.is_read_from(chunk, self.position.next)
            && !self.has_copy(chunk)
            && !self.plan.number(chunk).is_some_and(|n| self.is_begun(n))
            && !self.is_wanted(chunk)
    }

    /// Whether a chunk is still to be read out of turn.
    fn is_wanted(&self, chunk: ChunkPos) -> bool {
        let mut needed = self.wanted.iter().map(|&n| self.plan.chunk(n));
        needed.any(|at| self.plan.needed(at).contains(chunk)) && !self.has_copy(chunk)
    }

    /// Whether the old content of a chunk is kept because others need it too.
    pub(super) fn has_copy(&self, chunk: ChunkPos) -> bool {
        let area = self.area.as_ref();
        self.window.contains_key(&chunk) || area.is_some_and(|grid| grid.area.contains(chunk))
    }

    /// Whether a chunk is being computed, or further, or will be out of turn.
    pub(super) fn is_begun(&self, number: u64) -> bool {
        number < self.position.next || self.early.contains(&number) || self.wanted.contains(&number)
    }

    pub(super) fn is_written(&self, number: u64) -> bool {
        number < self.position.written || self.written_beyond.contains(&number)
    }

    pub(super) fn written_chunks(&self) -> u64 {
        self.position.written + self.written_beyond.len() as u64
    }

    /// Whether every chunk it has begun is written.
    pub(super) fn has_nothing_under_way(&self) -> bool {
        let early = self.early.range(self.position.next..).count() as u64;
        self.position.next + early == self.written_chunks()
    }

    /// What this edit still brings to a chunk it has begun.
    pub(super) fn pending(&self, chunk: ChunkPos) -> Pending<'_> {
        let number = self.plan.number(chunk);
        let Some(number) = number.filter(|&n| self.is_begun(n) && !self.is_written(n)) else {
            return if self.is_wanted(chunk) {
                Pending::Away
            } else {
                Pending::None
            };
        };
        let mut waiting = self.ready.iter().chain(&self.to_record);
        if let Some(column) = waiting.find(|column| column.number == number) {
            return Pending::Here(column);
        }
        let is_ending = self.end.is_some() || number >= self.chunks;
        // Only what the recorder has may still come then.
        let is_recording = self.recorded && self.recorder.is_none() && !self.closing;
        if is_ending && !is_recording {
            Pending::None
        } else {
            Pending::Away
        }
    }

    /// The heights of the sections that this guest writes next to a chunk.
    pub fn next_heights(&self) -> Option<(ChunkPos, Vec<i32>)> {
        let column = self.ready.front()?;
        let heights = column.unwritten().map(|at| at.y).collect();
        Some((column.chunk, heights))
    }

    /// Whether it has something for these sections that a guest is about to write.
    pub fn comes_before(&self, chunk: ChunkPos, heights: &[i32]) -> bool {
        matches!(self.pending(chunk), Pending::Here(column) if column.has_unwritten(heights))
    }

    /// Whether a guest has to wait until all of that is recorded.
    pub(super) fn makes_wait(&self, chunk: ChunkPos, heights: &[i32]) -> bool {
        match self.pending(chunk) {
            Pending::None => false,
            Pending::Away => true,
            Pending::Here(column) => {
                let is_ready = self.ready.iter().any(|ready| ready.number == column.number);
                !is_ready && column.has_unwritten(heights)
            }
        }
    }

    /// Whether it is an urgent edit that has only waited so far.
    pub fn may_pass_now(&self) -> bool {
        self.urgency == Urgency::Interactive && !self.begun && self.end.is_none()
    }

    /// What it needs for the next chunk out of turn.
    pub(super) fn early_reads(&self) -> Option<ChunkArea> {
        let &number = self.wanted.front()?;
        Some(self.plan.needed(self.plan.chunk(number)))
    }

    /// Writes what it has for these sections, before a guest does. Call it only if it
    /// [comes before](Self::comes_before).
    pub fn write_early<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        world: &mut impl WorldAccess,
        (chunk, heights): (ChunkPos, &[i32]),
        left_ns: u64,
    ) -> Result<(), WorldError> {
        let place = self.ready.iter().position(|column| column.chunk == chunk);
        let Some(mut column) = place.and_then(|place| self.ready.remove(place)) else {
            return Ok(());
        };
        let most = column.bring_forward(heights);
        self.write_part(tools, world, column, (most, left_ns))
    }
}
