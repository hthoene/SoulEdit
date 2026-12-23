//! `#saturate`: the block that is there in another colour, as light as it is.

use crate::common::state::Color;
use crate::parse::Named;
use crate::pattern::PatternPlan;
use crate::pattern::recolor::{color, tint};

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#saturate"],
    usage: "[r][g][b] or [#rrggbb]",
    example: "#saturate[255][128][0]",
    text: "pattern-mask.pattern.saturate",
    parse: |reader| {
        let color = color(reader)?;
        Ok(tint(reader, move |old| Color {
            lightness: old.lightness,
            ..color
        }))
    },
};
