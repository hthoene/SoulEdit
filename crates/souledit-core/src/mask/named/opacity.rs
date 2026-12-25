//! `#opacity`: blocks that take so much of the light that falls on them.

use super::light::levels;
use crate::mask::MaskPlan;
use crate::parse::{Named, ParseErrorKind};

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#opacity"],
    usage: "[min][max]",
    example: "#opacity[1][14]",
    text: "pattern-mask.mask.opacity",
    parse: |reader| {
        let levels = levels(reader)?;
        let states = reader.context().states.taking_light(&levels);
        let states = states.ok_or_else(|| reader.error_here(ParseErrorKind::NoOpacity))?;
        Ok(MaskPlan::states(states))
    },
};
