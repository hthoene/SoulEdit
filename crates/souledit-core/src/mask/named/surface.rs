//! `#surface`: blocks with air on at least one side.

use crate::common::state::{Direction, Fact, StateTable};
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#surface", "#exposed"],
    usage: "",
    example: "#surface",
    text: "pattern-mask.mask.surface",
    parse: |reader| Ok(near_air(&reader.context().states, &Direction::ALL)),
};

/// The blocks with air on at least one of these sides.
pub(crate) fn near_air(table: &StateTable, sides: &'static [Direction]) -> MaskPlan {
    let air = table.with_fact(Fact::Air);
    let near_air = MaskPlan::states(air.clone()).neighbors(sides, 1..=6, table);
    let block = MaskPlan::states(table.all_but(air));
    MaskPlan::all(vec![block, near_air], table)
}
