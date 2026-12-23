//! Patterns of one block.

use super::Pattern;
use crate::common::nbt::EncodedCompound;
use crate::common::pos::SectionPos;
use crate::common::section::{BlockEntity, BlockSet, SectionContent};
use crate::common::state::StateId;
use crate::op::Reach;
use crate::world::OldWorld;

/// The same state everywhere; [`StateId::KEEP`] leaves every block as it is.
#[derive(Clone, Copy, Debug)]
pub struct Single(pub StateId);

impl Pattern for Single {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn fill(&self, _: SectionPos, _: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        if self.0 != StateId::KEEP {
            new.blocks.fill_set(set, self.0);
        }
    }

    fn only_state(&self) -> Option<StateId> {
        Some(self.0).filter(|&state| state != StateId::KEEP)
    }
}

/// The same block with the same data everywhere.
#[derive(Clone, Debug)]
pub(super) struct WithData {
    pub state: StateId,
    pub data: EncodedCompound,
}

impl Pattern for WithData {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn fill(&self, _: SectionPos, _: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        new.blocks.fill_set(set, self.state);
        new.block_entities
            .extend(set.iter().map(|block| BlockEntity {
                block,
                data: self.data.clone(),
            }));
    }

    fn only_state(&self) -> Option<StateId> {
        Some(self.state)
    }
}
