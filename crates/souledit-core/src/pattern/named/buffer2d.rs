//! `#buffer2d`: as `#buffer`, but a click that changes a block takes its whole column.

use super::buffer::{Per, once};
use crate::parse::Named;
use crate::pattern::PatternPlan;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#buffer2d"],
    usage: "[pattern]",
    example: "#buffer2d[stone]",
    text: "pattern-mask.pattern.buffer2d",
    parse: |reader| once(reader, Per::Column),
};
