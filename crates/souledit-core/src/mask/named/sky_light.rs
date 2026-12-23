//! `#skylight`: blocks with so much light from the sky, whatever the time of day.

use super::light::{From, levels, lit};
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#skylight"],
    usage: "[min][max]",
    example: "#skylight[0][7]",
    text: "pattern-mask.mask.sky-light",
    parse: |reader| Ok(lit(From::Sky, levels(reader)?)),
};
