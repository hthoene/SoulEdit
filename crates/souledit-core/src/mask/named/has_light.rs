//! `#haslight`: blocks with any light.

use super::light::{From, lit};
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#haslight"],
    usage: "",
    example: "#haslight",
    text: "pattern-mask.mask.has-light",
    parse: |_| Ok(lit(From::Any, 1..=15)),
};
