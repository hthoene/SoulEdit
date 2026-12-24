//! `/brush gravity`: lets the blocks around the target fall.

use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::state::Fact;
use souledit_core::op::{Gravity, Operation};
use souledit_core::pattern::Single;
use soulkit::arguments;
use soulkit::command::{Preset, Setting};
use soulkit::command::kind::{SIZE, Whole};

use super::shape::{RADIUS, whole};
use super::{Brush, binds, checked_size};
use crate::clipboard::air;
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-gravity-radius", "The radius of /brush gravity."),
        height: Option<u32> = Setting('h', Whole(0_u32, 10_000)),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["gravity", "grav"],
        "souledit.brush.gravity",
        "brush.gravity",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = whole(checked_size(call, input.radius, RADIUS)?);
        let height = input.height.unwrap_or(radius);
        let square = BlockBox::new(target.at, target.at).grown(radius);
        let by = i32::try_from(height).unwrap_or(i32::MAX);
        let at_height = |corner: BlockPos, by: i32| BlockPos {
            y: target.at.y.saturating_add(by),
            ..corner
        };
        let area = BlockBox::new(at_height(square.min(), -by), at_height(square.max(), by));
        let region = call.region_of(target.world.clone(), Arc::new(area))?;
        let states = &target.context.states;
        let gravity = Gravity {
            shape: Arc::clone(&region.shape),
            floor: region.shape.bounds().min().y,
            air: states.with_fact(Fact::Air).clone(),
            left: Box::new(Single(air(states)?)),
            shared: Arc::clone(&target.context.shared),
        };
        Ok((region, Operation::Column(Box::new(gravity))).into())
    },
);
