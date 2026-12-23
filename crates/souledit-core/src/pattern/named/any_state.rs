//! `*oak_log`: a random state of a block for each position. States that are given stay.

use crate::parse::Named;
use crate::pattern::PatternPlan;
use crate::pattern::block::check_allowed;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["*"],
    usage: "block[state=value]",
    example: "*oak_log",
    text: "pattern-mask.pattern.any-state",
    parse: |reader| {
        let start = reader.at();
        let id = reader.block()?;
        let table = &reader.context().states;
        let block = table.block(id);
        check_allowed(reader, start, block.default_state())?;
        let filter = reader.states(Some(id))?;
        let states = block.states().filter_map(|n| table.state(n));
        Ok(PatternPlan::states(
            states.filter(|&state| filter.matches(block, state)),
        ))
    },
};
