//! Operations: what an edit computes. The engine decides when and where.

mod fall;
mod fill;
mod masked;
mod reach;
mod smooth;

pub use fall::FallingFill;
pub use fill::Fill;
pub use reach::Reach;
pub use smooth::{Smooth, natural_ground};

use std::fmt::Debug;

use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::SectionContent;
use crate::common::shared::Failure;
use crate::world::OldWorld;

/// What an edit does, by the way it goes through the world.
#[derive(Debug)]
pub enum Operation {
    /// Each section on its own, in any order.
    Block(Box<dyn BlockOperation>),
    /// Each chunk as a whole, for work from the top down.
    Column(Box<dyn ColumnOperation>),
}

/// An operation that computes section by section. Called in the background, several at once.
pub trait BlockOperation: Debug + Send + Sync {
    /// The blocks it may change; the engine asks for no section outside.
    fn bounds(&self) -> BlockBox;

    /// What it reads besides the section it computes.
    fn reach(&self) -> Reach;

    /// What went wrong while it was computed. From then on nothing it computes counts, and the
    /// engine ends the edit.
    fn failure(&self) -> Option<&Failure> {
        None
    }

    /// Computes one section. `new` starts as [`SectionContent::keep`]; only what changes has to
    /// be put in. Writing the old state again is allowed and counts as no change.
    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent);
}

/// An operation that computes chunk by chunk. Called in the background, several at once.
pub trait ColumnOperation: Debug + Send + Sync {
    /// The blocks it may change; the engine asks for no chunk outside.
    fn bounds(&self) -> BlockBox;

    /// What it reads besides the sections it computes.
    fn reach(&self) -> Reach;

    /// What went wrong while it was computed. From then on nothing it computes counts, and the
    /// engine ends the edit.
    fn failure(&self) -> Option<&Failure> {
        None
    }

    /// Computes the sections of a chunk that touch the bounds, the lowest one first. They start
    /// as [`SectionContent::keep`], as with [`BlockOperation::compute`].
    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]);
}

impl Operation {
    /// The blocks it may change.
    pub fn bounds(&self) -> BlockBox {
        match self {
            Self::Block(op) => op.bounds(),
            Self::Column(op) => op.bounds(),
        }
    }

    /// What it reads besides the sections it computes.
    pub fn reach(&self) -> Reach {
        match self {
            Self::Block(op) => op.reach(),
            Self::Column(op) => op.reach(),
        }
    }

    /// What went wrong while it was computed.
    pub fn failure(&self) -> Option<&Failure> {
        match self {
            Self::Block(op) => op.failure(),
            Self::Column(op) => op.failure(),
        }
    }
}
