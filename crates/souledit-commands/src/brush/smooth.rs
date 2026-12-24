//! `/brush smooth`: evens out the terrain around the target.

use std::sync::Arc;

use souledit_core::mask::MaskPlan;

use soulkit::arguments;
use soulkit::command::{Optional, Preset};
use soulkit::command::kind::{SIZE, Whole};

use super::{Brush, binds, checked_size};
use crate::blocks::BlockMask;
use crate::region::{checked_iterations, smoothing};
use souledit_core::common::pos::BlockBox;

use crate::SoulEdit;
use crate::sizes::{within_brush, within_passes};

/// The radius when none is typed.
const RADIUS: f64 = 2.0;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Preset(within_brush(SIZE, 2.0), "2", "brush-smooth-radius", "The radius of /brush smooth."),
        iterations: u32 = Preset(within_passes(Whole(1_u32, 1_000)), "4", "brush-smooth-iterations", "How often /brush smooth smooths with a click."),
        mask: Option<MaskPlan> = Optional(BlockMask),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["smooth"],
        "souledit.brush.smooth",
        "brush.smooth",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = checked_size(call, input.radius, RADIUS)?;
        let iterations = checked_iterations(call, input.iterations)?;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "from 0 to the largest u32"
        )]
        let cube = BlockBox::new(target.at, target.at).grown(radius as u32);
        let region = call.region_of(target.world.clone(), Arc::new(cube))?;
        let area = region.shape.bounds();
        let operation = smoothing(area, iterations, input.mask, target.context);
        Ok((region, operation).into())
    },
);
