//! `#nolight`: blocks without any light.

use super::light::{From, lit};
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#nolight"],
    usage: "",
    example: "#nolight",
    text: "pattern-mask.mask.no-light",
    parse: |_| Ok(lit(From::Any, 0..=0)),
};
