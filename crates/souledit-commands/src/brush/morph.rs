//! `/brush morph`: wears the terrain around the target away and lets it grow again.

use std::sync::Arc;

use souledit_core::common::state::Fact;
use souledit_core::op::{Morph, Operation, Pass};
use soulkit::arguments;
use soulkit::command::{Or, Preset};
use soulkit::command::kind::{SIZE, Whole};

use super::shape::BrushShape;
use super::{Brush, Stroked, Target, binds};
use crate::region::checked_iterations;
use crate::{Call, Failure, SoulEdit};
use crate::sizes::within_brush;

/// How many of the six neighbours a pass takes.
const NEIGHBORS: Whole<u32> = Whole(1, 6);
/// The number of passes.
const PASSES: Whole<u32> = Whole(0, 1_000);

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-morph-radius", "The radius of /brush morph."),
        min_erode: u32 = Or(NEIGHBORS, "3"),
        erode_passes: u32 = Or(PASSES, "1"),
        min_dilate: u32 = Or(NEIGHBORS, "3"),
        dilate_passes: u32 = Or(PASSES, "1"),
    }
}

/// Wears the terrain in a ball around the target away, then lets it grow.
pub fn morph(
    call: &Call<'_>,
    target: &Target<'_>,
    radius: f64,
    (erode, dilate): (Pass, Pass),
) -> Result<Stroked, Failure> {
    checked_iterations(call, erode.times)?;
    checked_iterations(call, dilate.times)?;
    let region = BrushShape::Sphere.region(call, target, radius)?;
    let morph = Morph {
        shape: Arc::clone(&region.shape),
        solid: target.context.states.with_fact(Fact::Solid).clone(),
        erode,
        dilate,
    };
    Ok((region, Operation::whole(morph)).into())
}

/// Passes that take so many neighbours.
pub const fn pass(neighbors: u32, times: u32) -> Pass {
    Pass { neighbors, times }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["morph"],
        "souledit.brush.morph",
        "brush.morph",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let passes = (
            pass(input.min_erode, input.erode_passes),
            pass(input.min_dilate, input.dilate_passes),
        );
        morph(call, target, input.radius, passes)
    },
);
