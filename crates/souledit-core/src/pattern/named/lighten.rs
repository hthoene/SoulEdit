//! `#lighten`: a lighter block of a similar colour than the one that is there.

use crate::parse::Named;
use crate::pattern::PatternPlan;
use crate::pattern::recolor::{Towards, shade};

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#lighten"],
    usage: "[randomize=true][max-complexity=100]",
    example: "#lighten[false][50]",
    text: "pattern-mask.pattern.lighten",
    parse: |reader| shade(reader, Towards::Light),
};
