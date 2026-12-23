//! `#darken`: a darker block of a similar colour than the one that is there.

use crate::parse::Named;
use crate::pattern::PatternPlan;
use crate::pattern::recolor::{Towards, shade};

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#darken"],
    usage: "[randomize=true][max-complexity=100]",
    example: "#darken[false][50]",
    text: "pattern-mask.pattern.darken",
    parse: |reader| shade(reader, Towards::Dark),
};
