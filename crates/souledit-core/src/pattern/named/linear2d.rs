//! `#linear2d`: the choices in diagonal stripes seen from above.

use super::linear3d::stripes;
use crate::parse::Named;
use crate::pattern::PatternPlan;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#linear2d", "#l2d"],
    usage: "[pattern,pattern][sx=1][sz=1]",
    example: "#linear2d[stone,dirt][2][2]",
    text: "pattern-mask.pattern.linear2d",
    parse: |reader| stripes(reader, [0, 2]),
};
