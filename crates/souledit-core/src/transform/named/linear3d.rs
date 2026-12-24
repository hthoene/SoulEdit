//! `#linear3d`: takes transforms in diagonal stripes, as the pattern of that name its choices.

use std::sync::Arc;

use super::linear::cycle;
use crate::parse::Named;
use crate::pattern::named::{SCALES, striped};
use crate::transform::{Step, TransformPlan};

pub const NAMED: Named<TransformPlan> = Named {
    names: &["#linear3d", "#l3d"],
    usage: "[transform,transform][sx=1][sy=1][sz=1][transform]",
    example: "#linear3d[#offset[0][1][0],#offset[0][0][0]][2][2][2]",
    text: "transform.linear3d",
    parse: |reader| {
        let (cycle, steps) = cycle(reader)?;
        let mut scales = [1.0; 3];
        for scale in &mut scales {
            if !reader.is_number_next() {
                break;
            }
            *scale = reader.bracket(|r| r.number(SCALES))?;
        }
        let pick = striped(reader.context().coordinates(), cycle, scales);
        Ok(TransformPlan(Step::Choice(Arc::new(pick), steps)))
    },
};
