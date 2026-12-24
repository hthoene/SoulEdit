//! Blocks connected to one of them: `/brush recursive`.

use std::collections::HashMap;
use std::sync::Arc;

use super::{BoxOperation, NewSections, Reach};
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::BlockSet;
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::common::state::Direction;
use crate::mask::Mask;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// Puts a pattern on a block and all that are connected to it inside of a shape.
#[derive(Debug)]
pub struct Connected {
    /// How far it may go.
    pub shape: Arc<dyn Shape>,
    /// Where it begins.
    pub from: BlockPos,
    /// Which blocks it goes through.
    pub mask: Arc<dyn Mask>,
    /// With what.
    pub pattern: Box<dyn Pattern>,
    /// That of the context the mask and the pattern were read with.
    pub shared: Arc<Shared>,
}

impl BoxOperation for Connected {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn reach(&self) -> Reach {
        self.mask.reach().and(self.pattern.reach())
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, old: &dyn OldWorld, new: &mut NewSections) {
        // Of each section the blocks it may go to and was not at yet, and those it was at.
        let mut sections: HashMap<SectionPos, (BlockSet, BlockSet)> = HashMap::new();
        let mut visit = |at: BlockPos| {
            let section = at.section();
            let (open, found) = sections.entry(section).or_insert_with(|| {
                let mut open = self.shape.blocks_in(section);
                if !open.is_empty() {
                    self.mask.retain(section, old, &mut open);
                }
                (open, BlockSet::EMPTY)
            });
            let is_open = open.contains(at.index());
            if is_open {
                open.remove(at.index());
                found.insert(at.index());
            }
            is_open
        };
        let mut next = Vec::new();
        if visit(self.from) {
            next.push(self.from);
        }
        while let Some(at) = next.pop() {
            let beside = Direction::ALL.map(|side| at.offset(side.offset()));
            next.extend(beside.into_iter().filter(|&at| visit(at)));
        }
        for (at, (_, found)) in sections {
            if !found.is_empty() {
                self.pattern.fill(at, old, &found, new.section(at));
            }
        }
    }
}
