//! `/brush snow`: covers the ground around the target with snow.

use std::sync::Arc;

use souledit_core::op::{Operation, Weather};
use soulkit::arguments;
use soulkit::command::kind::SIZE;
use soulkit::command::{Preset, Required, Switch};
use soulkit::message::Message;

use super::shape::{BrushShape, SHAPE};
use super::{Brush, binds};
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        shape: BrushShape = Required(SHAPE),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-snow-radius", "The radius of /brush snow."),
        stack: bool = Switch('s'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["snow"], "souledit.brush.snow", "brush.snow", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = input.shape.region(call, target, input.radius)?;
        let states = &target.context.states;
        let snow = Weather::snow(Arc::clone(&region.shape), input.stack, states);
        let snow = snow.ok_or_else(|| Message::new("common.starting"))?;
        Ok((region, Operation::Column(Box::new(snow))).into())
    },
);
