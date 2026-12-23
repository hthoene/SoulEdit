//! `#rmf`: the choices along winding ridges.

use crate::common::noise_field::Noise;
use crate::parse::Named;
use crate::pattern::PatternPlan;
use crate::pattern::noise::by_noise;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#rmf"],
    usage: "[scale=10][pattern,pattern]",
    example: "#rmf[10][stone,dirt]",
    text: "pattern-mask.pattern.rmf",
    parse: |reader| by_noise(reader, Noise::Ridged),
};
