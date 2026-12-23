//! `#solid`: blocks that stop movement.

use crate::common::state::Fact;
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#solid"],
    usage: "",
    example: "#solid",
    text: "pattern-mask.mask.solid",
    parse: |reader| {
        let table = &reader.context().states;
        Ok(MaskPlan::states(table.with_fact(Fact::Solid).clone()))
    },
};
