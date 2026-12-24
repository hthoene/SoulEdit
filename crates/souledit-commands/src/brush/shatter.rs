//! `/brush shatter`: cracks in the surface around the target.

use std::sync::Arc;

use souledit_core::op::{Cracks, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::{SIZE, Whole};
use soulkit::command::{Or, Required};

use super::shape::BrushShape;
use super::surface::exposed;
use super::{Brush, binds};
use crate::SoulEdit;
use crate::blocks::BlockPattern;

/// The radius when none is typed.
const RADIUS: f64 = 10.0;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Or(SIZE, "10"),
        count: usize = Or(Whole(1_usize, 1_000), "10"),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["shatter"], "souledit.brush.shatter", "brush.shatter", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = BrushShape::Sphere.region_of(call, target, (input.radius, RADIUS))?;
        let cracks = Cracks {
            shape: Arc::clone(&region.shape),
            mask: exposed(target.context)?,
            count: input.count,
            pattern: input.pattern,
            random: target.context.random(),
            shared: Arc::clone(&target.context.shared),
        };
        Ok((region, Operation::whole(cracks)).into())
    },
);
