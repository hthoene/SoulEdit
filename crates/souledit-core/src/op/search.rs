//! Operations that look at the world first and know only then what they change.

use std::fmt::Debug;

use super::{Operation, Reach};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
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
    fn step(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> SearchStep;
}

/// What comes after a step of a search.
#[derive(Debug)]
pub enum SearchStep {
    /// Another step with these chunks, best not more than [`CHUNKS_AT_ONCE`].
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
