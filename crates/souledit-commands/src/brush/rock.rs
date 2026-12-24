//! `/brush rock`: a ball with dents around the target.

use std::sync::Arc;

use souledit_core::common::shape::{Rock, Shape, Shell};
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::{SIZE, Whole};
use soulkit::command::{Or, Preset, Required, Switch};

use super::{Brush, binds, checked_size};
use crate::SoulEdit;
use crate::blocks::BlockPattern;
use crate::sizes::within_brush;

/// The radius when none is typed.
const RADIUS: f64 = 10.0;
/// With this frequency one dent lies on the way from the middle to the outside.
const ONE_DENT: f64 = 20.0;
/// A share in percent.
const PERCENT: Whole<u32> = Whole(0, 100);

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Preset(within_brush(SIZE, 10.0), "10", "brush-rock-radius", "The radius of /brush rock."),
        roundness: u32 = Or(PERCENT, "100"),
        frequency: u32 = Or(PERCENT, "30"),
        amplitude: u32 = Or(PERCENT, "50"),
        hollow: bool = Switch('h'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["rock"], "souledit.brush.rock", "brush.rock", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let rock = Rock {
            center: target.at,
            radius: checked_size(call, input.radius, RADIUS)?,
            roundness: f64::from(input.roundness) / 100.0,
            frequency: f64::from(input.frequency) / ONE_DENT,
            amplitude: f64::from(input.amplitude) / 100.0,
            random: target.context.random(),
        };
        let mut shape: Arc<dyn Shape> = Arc::new(rock);
        if input.hollow {
            shape = Arc::new(Shell::closed(shape));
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
