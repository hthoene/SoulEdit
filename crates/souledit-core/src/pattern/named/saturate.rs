//! `#saturate`: the block that is there in another colour, as light as it is.

use crate::common::state::Color;
use crate::parse::Named;
use crate::pattern::PatternPlan;
use crate::pattern::recolor::{color, strength, tint};

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#saturate"],
    usage: "[r][g][b][a=255] or [#rrggbb][a=255]",
    example: "#saturate[255][128][0]",
    text: "pattern-mask.pattern.saturate",
    parse: |reader| {
        let color = color(reader)?;
        let strength = strength(reader)?;
        Ok(tint(reader, move |old| {
            let full = Color {
                lightness: old.lightness,
                ..color
            };
            old.towards(full, strength)
        }))
    },
};
