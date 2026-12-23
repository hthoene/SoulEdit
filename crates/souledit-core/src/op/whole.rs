//! Operations that need all they read at once, such as those of several passes.

use std::collections::HashMap;
use std::fmt::Debug;

use super::{BlockOperation, Operation, Reach, SearchOperation, SearchStep};
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::SectionContent;
use crate::common::shared::Failure;
use crate::world::OldWorld;

/// An operation that computes its whole box in one piece. All of it is in memory at the same
/// time, so this is for small boxes such as those of brushes.
pub trait BoxOperation: Debug + Send + Sync {
    /// The blocks it may change.
    fn bounds(&self) -> BlockBox;

    /// What it reads besides the chunks its box touches.
    fn reach(&self) -> Reach;

    /// What went wrong while it was computed. The engine then ends the edit.
    fn failure(&self) -> Option<&Failure> {
        None
    }

    /// Computes everything. Chunks that could not be loaded have no sections in `old`.
    fn compute(&mut self, old: &dyn OldWorld, new: &mut NewSections);
}

/// New sections of any place, kept until they are written.
#[derive(Debug, Default)]
pub struct NewSections(HashMap<SectionPos, SectionContent>);

/// A [`BoxOperation`] before it is computed.
#[derive(Debug)]
struct Whole(Box<dyn BoxOperation>);

/// What is computed, on its way into the world.
#[derive(Debug)]
struct Prepared {
    bounds: BlockBox,
    sections: NewSections,
}

impl Operation {
    /// An operation that computes its whole box in one piece.
    pub fn whole(operation: impl BoxOperation + 'static) -> Self {
        Self::Search(Box::new(Whole(Box::new(operation))))
    }
}

impl NewSections {
    /// The new content of a section, [`SectionContent::keep`] at first.
    pub fn section(&mut self, at: SectionPos) -> &mut SectionContent {
        let keep = || SectionContent::keep(at.y);
        self.0.entry(at).or_insert_with(keep)
    }
}

impl SearchOperation for Whole {
    fn bounds(&self) -> BlockBox {
        self.0.bounds()
    }

    fn reach(&self) -> Reach {
        self.0.reach()
    }

    fn failure(&self) -> Option<&Failure> {
        self.0.failure()
    }

    fn step(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        let bounds = self.0.bounds();
        if chunks.is_empty() {
            return SearchStep::Read(bounds.chunks().collect());
        }
        let mut sections = NewSections::default();
        self.0.compute(old, &mut sections);
        if sections.0.is_empty() {
            return SearchStep::Done;
        }
        SearchStep::Go(Operation::Block(Box::new(Prepared { bounds, sections })))
    }
}

impl BlockOperation for Prepared {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn compute(&self, at: SectionPos, _: &dyn OldWorld, new: &mut SectionContent) {
        if let Some(section) = self.sections.0.get(&at) {
            new.blocks.copy_from(&section.blocks);
            new.block_entities.clone_from(&section.block_entities);
            if let Some(biomes) = &section.biomes {
                new.biomes_mut().copy_from(biomes);
            }
        }
    }
}
