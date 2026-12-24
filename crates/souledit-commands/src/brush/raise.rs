//! `/brush raise`: moves the blocks around the target up by one.

use std::sync::Arc;

use souledit_core::op::{Lift, Operation};
use soulkit::arguments;
use soulkit::command::{Preset, Required};
use soulkit::command::kind::SIZE;

use super::shape::{BrushShape, SHAPE};
use super::{Brush, Stroked, Target, binds};
use crate::clipboard::air;
use crate::{Call, Failure, Param, Reader, SoulEdit};
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        shape: BrushShape = Required(SHAPE),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-raise-radius", "The radius of /brush raise and lower."),
    }
}

/// The arguments of brushes that lift.
pub const PARAMS: &[Param] = Input::PARAMS;

/// Moves the blocks of the shape up by so many.
pub fn lift(
    given: &mut Reader<'_>,
    call: &Call<'_>,
    target: &Target<'_>,
    by: i32,
) -> Result<Stroked, Failure> {
    let input = Input::read(given)?;
    let region = input.shape.region(call, target, input.radius)?;
    let lift = Lift {
        shape: Arc::clone(&region.shape),
        by,
        air: air(&target.context.states)?,
    };
    Ok((region, Operation::Block(Box::new(lift))).into())
}

pub const BRUSH: Brush = Brush::new(
    binds(&["raise"], "souledit.brush.raise", "brush.raise", PARAMS),
    |given, call, target| lift(given, call, target, 1),
);
