//! `#existing`: everything but air.

use crate::common::state::Fact;
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#existing"],
    usage: "",
    example: "#existing",
    text: "pattern-mask.mask.existing",
    parse: |reader| {
        let table = &reader.context().states;
        Ok(MaskPlan::states(table.all_but(table.with_fact(Fact::Air))))
    },
};
