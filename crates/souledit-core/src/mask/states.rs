//! Blocks by their state.

use super::Mask;
use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::common::state::StateSet;
use crate::op::Reach;
use crate::world::OldWorld;

/// Blocks whose state is in the set.
#[derive(Debug)]
pub struct States(pub StateSet);

impl Mask for States {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        match old.section(at) {
            Some(content) => set.intersect(&content.blocks.matching(&self.0)),
            None => *set = BlockSet::EMPTY,
        }
    }
}
