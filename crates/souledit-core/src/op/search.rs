//! Operations that look at the world first and know only then what they change.

use std::fmt::Debug;
use std::ops::RangeInclusive;

use super::{Operation, Reach};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos, SectionPos};
use crate::common::shared::Failure;
use crate::world::OldWorld;

/// As many chunks as a search should ask for at once: enough to keep the world's thread busy for
/// a tick, few enough to hold in memory together.
pub const CHUNKS_AT_ONCE: usize = 64;

/// A search through the world that goes from chunk to chunk as it likes. Called in the
/// background, one step after another. What it finds becomes another operation, a result for
/// somebody else or both.
pub trait SearchOperation: Debug + Send + Sync {
    /// A box around all it looks at and all that the operation after it may change.
    fn bounds(&self) -> BlockBox;

    /// These chunks one by one, if they are only a small part of those in the bounds.
    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        None
    }

    /// What it reads besides the chunks it asks for.
    fn reach(&self) -> Reach;

    /// Whether later edits inside the bounds wait until it is over. Only a search after which
    /// nothing is changed can do without, and it may then see parts of those edits.
    fn holds_others(&self) -> bool {
        true
    }

    /// Whether it begins only when all edits before it that may touch its bounds are over and closed,
    /// not just the chunks it reads free.
    fn waits_for_all(&self) -> bool {
        false
    }

    /// How many chunks of the bounds are done, for the progress of a search that asks for none.
    fn seen(&self) -> Option<u64> {
        None
    }

    /// What went wrong. The engine then ends the edit.
    fn failure(&self) -> Option<&Failure> {
        None
    }

    /// The memory it holds between two steps.
    fn bytes(&self) -> usize {
        0
    }

    /// Goes on with the chunks it asked for in the step before; there are none in the first one.
    /// In `old` those that could not be loaded have no sections, like heights outside the world.
    ///
    /// A long step should answer [`SearchStep::Again`] after every section or so: in the WASM build
    /// the worlds wait while it runs.
    fn step(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> SearchStep;

    /// The same, but goes on until it is known what comes next.
    fn whole_step(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        loop {
            match self.step(chunks, old) {
                SearchStep::Again => {}
                next => return next,
            }
        }
    }
}

/// The way through the sections of the chunks that a search has asked for, for searches that look
/// at one section after another.
#[derive(Debug, Default)]
pub(crate) struct Walk(usize);

impl Walk {
    /// The next section, chunk by chunk from the lowest one up; `None` once after the last, then
    /// it begins anew.
    pub fn next(
        &mut self,
        chunks: &[ChunkPos],
        heights: &RangeInclusive<i32>,
    ) -> Option<SectionPos> {
        let count = heights.clone().count().max(1);
        let chunk = chunks.get(self.0 / count);
        let y = heights.clone().nth(self.0 % count);
        let Some((chunk, y)) = chunk.zip(y) else {
            self.0 = 0;
            return None;
        };
        self.0 += 1;
        Some(chunk.section(y))
    }
}

/// What comes after a step of a search.
#[derive(Debug)]
pub enum SearchStep {
    /// Another step with the same chunks. The engine may do something else in between.
    Again,
    /// Another step with these chunks, best not more than [`CHUNKS_AT_ONCE`]; with none if it
    /// has enough to do without.
    Read(Vec<ChunkPos>),
    /// This operation, which may be another search.
    Go(Operation),
    /// Nothing; the edit is over.
    Done,
}

/// Ends at once.
#[derive(Debug)]
pub(super) struct Nothing;

impl SearchOperation for Nothing {
    fn bounds(&self) -> BlockBox {
        let origin = BlockPos::new(0, 0, 0);
        BlockBox::new(origin, origin)
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn holds_others(&self) -> bool {
        false
    }

    fn step(&mut self, _: &[ChunkPos], _: &dyn OldWorld) -> SearchStep {
        SearchStep::Done
    }
}
