//! Operations that need all they read at once, such as those of several passes.

use std::collections::HashMap;
use std::fmt::Debug;
use std::sync::OnceLock;

use super::{BlockOperation, Operation, Reach};
use crate::common::pos::{BlockBox, SectionPos};
use crate::common::section::SectionContent;
use crate::common::shared::Failure;
use crate::world::OldWorld;

/// An operation that computes its whole box in one piece. All of it is in memory at the same
/// time, so this is for small boxes such as those of brushes.
pub trait BoxOperation: Debug + Send + Sync {
    /// The blocks it may change.
    fn bounds(&self) -> BlockBox;

    /// What it reads around its box.
    fn reach(&self) -> Reach;

    /// What went wrong while it was computed. The engine then ends the edit.
    fn failure(&self) -> Option<&Failure> {
        None
    }

    /// Computes everything. Chunks that could not be loaded have no sections in `old`.
    fn compute(&self, old: &dyn OldWorld, new: &mut NewSections);
}

/// New sections of any place, kept until they are written.
#[derive(Debug, Default)]
pub struct NewSections(HashMap<SectionPos, SectionContent>);

/// A [`BoxOperation`] as one that goes through the world: the first section that is asked for
/// computes all of them. So the engine reads once and writes in the next tick.
#[derive(Debug)]
struct Whole {
    operation: Box<dyn BoxOperation>,
    computed: OnceLock<NewSections>,
}

impl Operation {
    /// An operation that computes its whole box in one piece.
    pub fn whole(operation: impl BoxOperation + 'static) -> Self {
        Self::Block(Box::new(Whole {
            operation: Box::new(operation),
            computed: OnceLock::new(),
        }))
    }
}

impl NewSections {
    /// The new content of a section, [`SectionContent::keep`] at first.
    pub fn section(&mut self, at: SectionPos) -> &mut SectionContent {
        let keep = || SectionContent::keep(at.y);
        self.0.entry(at).or_insert_with(keep)
    }
}

impl BlockOperation for Whole {
    fn bounds(&self) -> BlockBox {
        self.operation.bounds()
    }

    fn reach(&self) -> Reach {
        let reach = self.operation.reach();
        let around = Reach::area(self.bounds().grown(reach.blocks));
        around.and(Reach { blocks: 0, ..reach })
    }

    fn failure(&self) -> Option<&Failure> {
        self.operation.failure()
    }

    fn can_repeat(&self) -> bool {
        false
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        let computed = self.computed.get_or_init(|| {
            let mut sections = NewSections::default();
            self.operation.compute(old, &mut sections);
            sections
        });
        if let Some(section) = computed.0.get(&at) {
            new.blocks.copy_from(&section.blocks);
            new.block_entities.clone_from(&section.block_entities);
            if let Some(biomes) = &section.biomes {
                new.biomes_mut().copy_from(biomes);
            }
        }
    }
}
