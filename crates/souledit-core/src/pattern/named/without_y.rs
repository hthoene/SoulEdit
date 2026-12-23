//! `#!y`: the same result all along y.

use super::relative::without;
use crate::parse::Named;
use crate::pattern::PatternPlan;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#!y"],
    usage: "[pattern]",
    example: "#!y[stone,dirt]",
    text: "pattern-mask.pattern.without-y",
    parse: |reader| without(reader, 1),
};
