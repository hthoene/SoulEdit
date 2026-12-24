//! `#color`: the full block whose colour is nearest.

use crate::common::state::Wanted;
use crate::parse::{Named, ParseErrorKind};
use crate::pattern::PatternPlan;
use crate::pattern::recolor::color;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#color"],
    usage: "[r][g][b] or [#rrggbb]",
    example: "#color[255][128][0]",
    text: "pattern-mask.pattern.color",
    parse: |reader| {
        let start = reader.at();
        let context = reader.context();
        let table = &context.states;
        let wanted = Wanted {
            color: color(reader)?,
            lightness: (f32::NEG_INFINITY, f32::INFINITY),
            max_unevenness: 100,
            forbidden: &context.forbidden,
        };
        let [nearest] = context.colors.nearest(table, &wanted);
        let block = nearest
            .ok_or_else(|| reader.error_since(start, ParseErrorKind::NoColoredBlock))?;
        Ok(PatternPlan::state(table.block(block).default_state()))
    },
};
