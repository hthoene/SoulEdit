//! `#averagecolor`: the block halfway between the colour that is there and another one.

use crate::common::state::Color;
use crate::parse::Named;
use crate::pattern::PatternPlan;
use crate::pattern::recolor::{color, tint};

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#averagecolor"],
    usage: "[r][g][b] or [#rrggbb]",
    example: "#averagecolor[255][128][0]",
    text: "pattern-mask.pattern.average-color",
    parse: |reader| {
        let color = color(reader)?;
        Ok(tint(reader, move |old| Color {
            lightness: f32::midpoint(old.lightness, color.lightness),
            red: f32::midpoint(old.red, color.red),
            yellow: f32::midpoint(old.yellow, color.yellow),
        }))
    },
};
