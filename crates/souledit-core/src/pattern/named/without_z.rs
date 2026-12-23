//! `#!z`: the same result all along z.

use super::relative::without;
use crate::parse::Named;
use crate::pattern::PatternPlan;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#!z"],
    usage: "[pattern]",
    example: "#!z[stone,dirt]",
    text: "pattern-mask.pattern.without-z",
    parse: |reader| without(reader, 2),
};
