//! `#surfaceangle`: the top blocks of the ground where it is this steep.

use super::slope::slope;
use crate::mask::MaskPlan;
use crate::mask::ground::HEIGHT;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#surfaceangle"],
    usage: "[min][max][depth=1]",
    example: "#surfaceangle[30][90][3]",
    text: "pattern-mask.mask.surface-angle",
    parse: |reader| {
        let mut angle = || reader.bracket(|r| r.number(0.0..=90.0));
        let angles = [angle()?, angle()?];
        let depth = reader.optional_bracket(|r| r.integer(1..=HEIGHT))?;
        Ok(slope(reader, true, angles, depth.unwrap_or(1)))
    },
};
