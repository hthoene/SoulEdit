//! `/brush snowsmooth`: evens out the terrain around the target with layers of snow.

use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::mask::MaskPlan;
use soulkit::arguments;
use soulkit::command::kind::{SIZE, Whole};
use soulkit::command::{Or, Setting};

use super::{Brush, binds, checked_size, whole};
use crate::SoulEdit;
use crate::blocks::BlockMask;
use crate::region::{checked_iterations, snow_smoothing};

/// The radius when none is typed.
const RADIUS: f64 = 2.0;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Or(SIZE, "2"),
        iterations: u32 = Or(Whole(1_u32, 1_000), "4"),
        blocks: Option<u32> = Setting('l', Whole(0_u32, 1_000)),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["snowsmooth"], "souledit.brush.snowsmooth", "brush.snowsmooth", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = checked_size(call, input.radius, RADIUS)?;
        let iterations = checked_iterations(call, input.iterations)?;
        let cube = BlockBox::new(target.at, target.at).grown(whole(radius));
        let region = call.region_of(target.world.clone(), Arc::new(cube))?;
        let snow = (input.blocks, input.mask);
        let operation = snow_smoothing(region.shape.bounds(), iterations, snow, target.context)?;
        Ok((region, operation).into())
    },
);
