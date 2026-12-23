//! `#surface`: blocks with air on at least one side.

use crate::common::state::{Direction, Fact};
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#surface", "#exposed"],
    usage: "",
    example: "#surface",
    text: "pattern-mask.mask.surface",
    parse: |reader| {
        let table = &reader.context().states;
        let air = table.with_fact(Fact::Air);
        let near_air = MaskPlan::states(air.clone()).neighbors(&Direction::ALL, 1..=6, table);
        let block = MaskPlan::states(table.all_but(air));
        Ok(MaskPlan::all(vec![block, near_air], table))
    },
};
