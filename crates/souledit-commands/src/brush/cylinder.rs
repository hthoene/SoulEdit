//! `/brush cylinder`: an upright cylinder on the target.

use std::sync::Arc;

use souledit_core::common::shape::{Cylinder, Shape, Shell};
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Or, Required, Switch};
use soulkit::command::kind::{SIZE, Whole};
use soulkit::message::Message;

use super::{Brush, binds, checked_size};
use crate::blocks::BlockPattern;
use crate::SoulEdit;

/// The radius when none is typed.
const RADIUS: f64 = 2.0;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Or(SIZE, "2"),
        height: i32 = Or(Whole(-10_000, 10_000), "1"),
        hollow: bool = Switch('h'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["cylinder", "cyl", "c"],
        "souledit.brush.cylinder",
        "brush.cylinder",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = checked_size(call, input.radius, RADIUS)?;
        checked_size(call, f64::from(input.height.abs()), 1.0)?;
        if input.height == 0 {
            return Err(Message::new("brush.cylinder.no-height").into());
        }
        // The target is the first layer in both directions.
        let end = target.at.y + input.height - input.height.signum();
        let mut shape: Arc<dyn Shape> = Arc::new(Cylinder::new(target.at, [radius; 2], end));
        if input.hollow {
            shape = Arc::new(Shell::open(shape));
        }
        let region = call.region_of(target.world.clone(), shape)?;
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: None,
            pattern: input.pattern,
            shared: Arc::clone(&target.context.shared),
        };
        Ok((region, Operation::Block(Box::new(fill))).into())
    },
);
