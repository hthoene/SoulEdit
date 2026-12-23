//! Patterns that make the new state of a block from its old one.

use std::fmt::{self, Debug};
use std::sync::Arc;

use super::Pattern;
use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::{Fact, StateId, StateTable};
use crate::op::Reach;
use crate::world::OldWorld;

/// Turns states into others. A block that stays the same kind keeps its data.
pub struct Change {
    table: Arc<StateTable>,
    change: Box<dyn Fn(StateId) -> Option<StateId> + Send + Sync>,
}

impl Change {
    /// `change` answers what an old state turns into, `None` if it stays. It is asked once per
    /// state of a section.
    pub fn new(
        table: Arc<StateTable>,
        change: impl Fn(StateId) -> Option<StateId> + Send + Sync + 'static,
    ) -> Self {
        Self {
            table,
            change: Box::new(change),
        }
    }
}

impl Pattern for Change {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let Some(old) = old.section(at) else {
            return;
        };
        new.blocks
            .fill_from(set, &old.blocks, |block| block, &*self.change);
        let with_data = self.table.with_fact(Fact::BlockEntity);
        for entity in &old.block_entities {
            let states = [old, new].map(|content| content.blocks.get(entity.block));
            let [before, after] = states.map(|state| self.table.block_of(state));
            let same = before.zip(after).is_some_and(|(b, a)| std::ptr::eq(b, a));
            if same && set.contains(entity.block) && with_data.contains(states[1]) {
                new.block_entities.push(entity.clone());
            }
        }
    }
}

impl Debug for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Change").finish_non_exhaustive()
    }
}
