//! `#relative`: what a pattern gives if coordinates count from the clicked block or from the place
//! where the sender builds. The old blocks a pattern looks at stay those of the place itself.

use crate::common::coordinates::Coordinates;
use crate::parse::{Named, ParseError, Reader};
use crate::pattern::{PatternPlan, pattern};

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#relative", "#~"],
    usage: "[pattern]",
    example: "#relative[#linear3d[stone,dirt]]",
    text: "pattern-mask.pattern.relative",
    parse: |reader| {
        let origin = Some(reader.origin()?);
        let coordinates = Coordinates {
            origin,
            ..reader.context().coordinates()
        };
        inside(reader, coordinates)
    },
};

/// Reads a pattern that is the same all along an axis.
pub(super) fn without(reader: &mut Reader<'_>, axis: usize) -> Result<PatternPlan, ParseError> {
    let mut coordinates = reader.context().coordinates();
    coordinates.hidden[axis] = true;
    inside(reader, coordinates)
}

fn inside(reader: &mut Reader<'_>, coordinates: Coordinates) -> Result<PatternPlan, ParseError> {
    let context = reader.context();
    context.with_coordinates(coordinates, || {
        // Random choices are made up here, so that they too see these coordinates.
        let plan = reader.bracket(pattern)?;
        let looks = plan.looks();
        Ok(PatternPlan::looking(plan.into_pattern(context), looks))
    })
}
