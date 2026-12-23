//! `^[open=false]`: blocks with certain state values, or without such a state; `^=[open=false]`
//! only those that have it.

use crate::common::state::{Block, StateId};
use crate::mask::MaskPlan;
use crate::parse::{Named, ParseErrorKind, StateFilter};

pub const NAMED: Named<MaskPlan> = Named {
    names: &["^"],
    usage: "[state=value] or =[state=value]",
    example: "^[facing=north]",
    text: "pattern-mask.mask.with-state",
    parse: |reader| {
        let matches: fn(&StateFilter, &Block, StateId) -> bool = if reader.eat("=") {
            StateFilter::matches
        } else {
            StateFilter::matches_where_known
        };
        if reader.peek() != Some('[') {
            return Err(reader.error_here(ParseErrorKind::Expected('[')));
        }
        let filter = reader.states(None)?;
        let table = &reader.context().states;
        let states = table.states().filter(|&state| {
            let block = table.block_of(state);
            block.is_some_and(|block| matches(&filter, block, state))
        });
        Ok(MaskPlan::states(states.collect()))
    },
};
