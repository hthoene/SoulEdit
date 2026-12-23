//! `#fullcube`: blocks that fill their whole cube.

use crate::common::state::Fact;
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#fullcube"],
    usage: "",
    example: "#fullcube",
    text: "pattern-mask.mask.full-cube",
    parse: |reader| {
        let table = &reader.context().states;
        Ok(MaskPlan::states(table.with_fact(Fact::FullCube).clone()))
    },
};
