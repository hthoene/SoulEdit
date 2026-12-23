//! `#blocklight`: blocks with so much light from torches and the like.

use super::light::{From, levels, lit};
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#blocklight"],
    usage: "[min][max]",
    example: "#blocklight[8][15]",
    text: "pattern-mask.mask.block-light",
    parse: |reader| Ok(lit(From::Blocks, levels(reader)?)),
};
