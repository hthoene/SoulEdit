//! `^acacia_stairs`, `^##stairs` and `^[half=top]`: another kind of block or other state values,
//! while the rest of the old state stays.

use std::sync::Arc;

use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::{BlockId, Fact, StateId, StateTable};
use crate::op::Reach;
use crate::parse::{Named, ParseErrorKind, StateFilter};
use crate::pattern::block::check_allowed;
use crate::pattern::{Pattern, PatternPlan};
use crate::world::OldWorld;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["^"],
    usage: "block[state=value]",
    example: "^stone",
    text: "pattern-mask.pattern.apply",
    parse: |reader| {
        let start = reader.at();
        let table = &reader.context().states;
        let tag = reader.eat("##");
        let kinds = if tag {
            reader.tag()?.iter().copied().map(Some).collect()
        } else if reader.peek() == Some('[') {
            vec![None]
        } else {
            vec![Some(reader.block()?)]
        };
        for &id in kinds.iter().flatten() {
            check_allowed(reader, start, table.block(id).default_state())?;
        }
        let of = kinds.first().copied().flatten().filter(|_| !tag);
        let values = Arc::new(reader.states(of)?);
        if kinds == [None] && values.is_empty() {
            return Err(reader.error_here(ParseErrorKind::NoName));
        }
        let plan = |kind| {
            let apply = Apply {
                kind,
                values: values.clone(),
                table: table.clone(),
            };
            (PatternPlan::other(apply), 1.0)
        };
        Ok(PatternPlan::mix(kinds.into_iter().map(plan).collect()))
    },
};

#[derive(Debug)]
struct Apply {
    /// The new kind of block, `None` to keep the old one.
    kind: Option<BlockId>,
    values: Arc<StateFilter>,
    table: Arc<StateTable>,
}

impl Apply {
    /// What an old state turns into, `None` if it stays.
    fn change(&self, old: StateId) -> Option<StateId> {
        let from = self.table.block_of(old)?;
        let (block, state) = match self.kind {
            None => (from, old),
            Some(id) => {
                let block = self.table.block(id);
                let shared = block.properties().iter().filter_map(|property| {
                    let value = from.value(old, from.property(property.name())?)?;
                    Some((property, value))
                });
                let state = shared.fold(block.default_state(), |state, (property, value)| {
                    block.with(state, property, value).unwrap_or(state)
                });
                (block, state)
            }
        };
        Some(self.values.put_into(block, state)).filter(|&new| new != old)
    }
}

impl Pattern for Apply {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let Some(old) = old.section(at) else {
            return;
        };
        new.blocks
            .fill_from(set, &old.blocks, |block| block, |state| self.change(state));
        // A block that stays the same kind keeps its data.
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
