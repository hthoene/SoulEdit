//! Masks that only look at the state of the block itself.

use super::Mask;
use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::common::state::{Fact, StateSet, StateTable};
use crate::op::Reach;
use crate::world::OldWorld;

/// Blocks with one of a set of states.
#[derive(Clone, Debug)]
pub struct States {
    states: StateSet,
    /// Whether positions above and below the world match.
    outside: bool,
}

impl States {
    /// The mask for a set of states. Positions above and below the world count as `void_air`.
    pub fn new(states: StateSet, table: &StateTable) -> Self {
        let void = table.find("void_air").map_or_else(
            || table.with_fact(Fact::Air).iter().next(),
            |id| Some(table.block(id).default_state()),
        );
        Self {
            outside: void.is_some_and(|void| states.contains(void)),
            states,
        }
    }
}

impl Mask for States {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        match old.section(at) {
            Some(content) => content.blocks.retain_matching(set, &self.states),
            None if self.outside => {}
            None => *set = BlockSet::EMPTY,
        }
    }
}
