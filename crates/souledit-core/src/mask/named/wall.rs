//! `#wall`: blocks with air on at least one of the four horizontal sides.

use super::near_air;
use crate::mask::MaskPlan;
use crate::mask::grammar::SIDES;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#wall"],
    usage: "",
    example: "#wall",
    text: "pattern-mask.mask.wall",
    parse: |reader| Ok(near_air(&reader.context().states, SIDES)),
};
