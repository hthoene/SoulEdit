//! `#liquid`: water and lava.

use crate::common::state::Fact;
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#liquid"],
    usage: "",
    example: "#liquid",
    text: "pattern-mask.mask.liquid",
    parse: |reader| {
        let table = &reader.context().states;
        Ok(MaskPlan::states(table.with_fact(Fact::Liquid).clone()))
    },
};
