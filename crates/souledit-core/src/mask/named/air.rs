//! `#air`: the kinds of air.

use crate::common::state::Fact;
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#air"],
    usage: "",
    example: "#air",
    text: "pattern-mask.mask.air",
    parse: |reader| {
        let table = &reader.context().states;
        Ok(MaskPlan::states(table.with_fact(Fact::Air).clone()))
    },
};
