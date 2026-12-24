//! `#averagecolor`: the block halfway between the colour that is there and another one.

use crate::parse::Named;
use crate::pattern::PatternPlan;
use crate::pattern::recolor::{color, strength, tint};

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#averagecolor"],
    usage: "[r][g][b][a=255] or [#rrggbb][a=255]",
    example: "#averagecolor[255][128][0]",
    text: "pattern-mask.pattern.average-color",
    parse: |reader| {
        let color = color(reader)?;
        let share = strength(reader)? / 2.0;
        Ok(tint(reader, move |old| old.towards(color, share)))
    },
};
