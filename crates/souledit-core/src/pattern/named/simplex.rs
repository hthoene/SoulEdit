//! `#simplex`: the choices in round patches.

use crate::common::noise_field::Noise;
use crate::parse::Named;
use crate::pattern::PatternPlan;
use crate::pattern::noise::by_noise;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#simplex"],
    usage: "[scale=10][pattern,pattern]",
    example: "#simplex[10][stone,dirt]",
    text: "pattern-mask.pattern.simplex",
    parse: |reader| by_noise(reader, Noise::Simplex),
};
