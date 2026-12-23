//! `#offset`: a mask asked at a shifted position.

use crate::mask::{MaskPlan, mask};
use crate::parse::{MAX_DISTANCE, Named};

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#offset"],
    usage: "[dx][dy][dz][mask]",
    example: "#offset[0][-2][0][stone]",
    text: "pattern-mask.mask.offset",
    parse: |reader| {
        let mut offset = [0; 3];
        for distance in &mut offset {
            *distance = reader.bracket(|r| r.integer(-MAX_DISTANCE..=MAX_DISTANCE))?;
        }
        let start = reader.at();
        let plan = reader.bracket(mask)?;
        let plan = plan.moved(offset, &reader.context().states);
        reader.check_looks(start, plan.looks())?;
        Ok(plan)
    },
};
