//! `#brightness`: blocks that give so much light themselves.

use super::light::levels;
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#brightness"],
    usage: "[min][max]",
    example: "#brightness[1][15]",
    text: "pattern-mask.mask.brightness",
    parse: |reader| {
        let levels = levels(reader)?;
        Ok(MaskPlan::states(
            reader.context().states.giving_light(&levels),
        ))
    },
};
