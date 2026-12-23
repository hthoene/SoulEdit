//! `#voronoi`: the choices in cells with straight borders.

use crate::common::noise_field::Noise;
use crate::parse::Named;
use crate::pattern::PatternPlan;
use crate::pattern::noise::by_noise;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#voronoi"],
    usage: "[scale=10][pattern,pattern]",
    example: "#voronoi[10][stone,dirt]",
    text: "pattern-mask.pattern.voronoi",
    parse: |reader| by_noise(reader, Noise::Voronoi),
};
