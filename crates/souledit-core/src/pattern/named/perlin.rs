//! `#perlin`: the choices in patches that follow the axes a little.

use crate::common::noise_field::Noise;
use crate::parse::Named;
use crate::pattern::PatternPlan;
use crate::pattern::noise::by_noise;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#perlin"],
    usage: "[scale=10][pattern,pattern]",
    example: "#perlin[10][stone,dirt]",
    text: "pattern-mask.pattern.perlin",
    parse: |reader| by_noise(reader, Noise::Perlin),
};
