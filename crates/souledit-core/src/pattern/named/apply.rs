//! `^acacia_stairs`, `^##stairs` and `^[half=top]`: another kind of block or other state values,
//! while the rest of the old state stays.

use std::sync::Arc;

use crate::common::state::{BlockId, StateId, StateTable};
use crate::parse::{Named, ParseErrorKind, StateFilter};
use crate::pattern::block::check_allowed;
use crate::pattern::{Change, PatternPlan};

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
            let change = Change::new(table.clone(), move |old| apply.change(old));
            (PatternPlan::other(change), 1.0)
        };
        Ok(PatternPlan::mix(kinds.into_iter().map(plan).collect()))
    },
};

/// The state of another kind of block that has all values which both kinds know.
pub(in crate::pattern) fn as_kind(table: &StateTable, old: StateId, id: BlockId) -> Option<StateId> {
    let (from, block) = (table.block_of(old)?, table.block(id));
    let shared = block.properties().iter().filter_map(|property| {
        let value = from.value(old, from.property(property.name())?)?;
        Some((property, value))
    });
    Some(
        shared.fold(block.default_state(), |state, (property, value)| {
            block.with(state, property, value).unwrap_or(state)
        }),
    )
}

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
            Some(id) => (self.table.block(id), as_kind(&self.table, old, id)?),
        };
        Some(self.values.put_into(block, state)).filter(|&new| new != old)
    }
}
