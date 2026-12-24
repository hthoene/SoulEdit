//! `/brush sphere`: a ball around the target.

use std::sync::Arc;

use souledit_core::common::shape::{Ellipsoid, Shape, Shell};
use souledit_core::common::state::Fact;
use souledit_core::op::{FallingFill, Fill, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Preset, Required, Switch};
use soulkit::command::kind::SIZE;

use super::{Brush, binds, checked_size};
use crate::blocks::BlockPattern;
use crate::SoulEdit;
use crate::sizes::within_brush;

/// The radius when none is typed.
const RADIUS: f64 = 2.0;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Preset(within_brush(SIZE, 2.0), "2", "brush-sphere-radius", "The radius of /brush sphere."),
        hollow: bool = Switch('h'),
        falling: bool = Switch('f'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["sphere", "s"],
        "souledit.brush.sphere",
        "brush.sphere",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = checked_size(call, input.radius, RADIUS)?;
        let mut shape: Arc<dyn Shape> = Arc::new(Ellipsoid::new(target.at, [radius; 3]));
        if input.hollow {
            shape = Arc::new(Shell::closed(shape));
        }
        let region = call.region_of(target.world.clone(), shape)?;
        let shape = Arc::clone(&region.shape);
        let shared = Arc::clone(&target.context.shared);
        let pattern = input.pattern;
        let operation = if input.falling {
            let heights = call.host.heights(&region.world);
            let lowest = shape.bounds().min().y;
            Operation::Column(Box::new(FallingFill {
                shape,
                floor: heights.map_or(lowest, |heights| *heights.start()),
                ground: target.context.states.with_fact(Fact::Solid).clone(),
                pattern,
                shared,
            }))
        } else {
            Operation::Block(Box::new(Fill {
                shape,
                mask: None,
                pattern,
                shared,
            }))
        };
        Ok((region, operation).into())
    },
);
