//! `#!x`: the same result all along x.

use super::relative::without;
use crate::parse::Named;
use crate::pattern::PatternPlan;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#!x"],
    usage: "[pattern]",
    example: "#!x[stone,dirt]",
    text: "pattern-mask.pattern.without-x",
    parse: |reader| without(reader, 0),
};
