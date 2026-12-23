//! `#desaturate`: the block that is there with less colour, as light as it is.

use crate::common::state::Color;
use crate::parse::Named;
use crate::pattern::PatternPlan;
use crate::pattern::recolor::tint;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#desaturate"],
    usage: "[percent]",
    example: "#desaturate[50]",
    text: "pattern-mask.pattern.desaturate",
    parse: |reader| {
        let percent = reader.bracket(|r| r.number(0.0..=100.0))?;
        #[allow(clippy::cast_possible_truncation, reason = "between 0 and 1")]
        let left = (1.0 - percent / 100.0) as f32;
        Ok(tint(reader, move |old| Color {
            red: old.red * left,
            yellow: old.yellow * left,
            ..old
        }))
    },
};
