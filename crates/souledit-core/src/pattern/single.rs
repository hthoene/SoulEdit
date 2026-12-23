//! The same block everywhere.

use super::Pattern;
use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::StateId;
use crate::op::Reach;
use crate::world::OldWorld;

/// One state for every block.
#[derive(Debug)]
pub struct Single(pub StateId);

impl Pattern for Single {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn fill(&self, _: SectionPos, _: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        new.blocks.fill_set(set, self.0);
    }
}
