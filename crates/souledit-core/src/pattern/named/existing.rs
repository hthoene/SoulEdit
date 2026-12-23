//! `#existing`: the block that is there.

use crate::common::state::StateId;
use crate::parse::Named;
use crate::pattern::PatternPlan;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#existing"],
    usage: "",
    example: "90%#existing,10%stone",
    text: "pattern-mask.pattern.existing",
    parse: |_| Ok(PatternPlan::state(StateId::KEEP)),
};
