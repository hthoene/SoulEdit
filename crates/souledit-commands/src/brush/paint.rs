//! `/brush paint`: does something to blocks around the target that touch air.

use soulkit::arguments;
use soulkit::command::kind::{Decimal, SIZE};
use soulkit::command::{Or, Preset, Required};

use super::action::{Action, OneAction, act};
use super::shape::{BrushShape, SHAPE};
use super::{Brush, binds};
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        shape: BrushShape = Required(SHAPE),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-paint-radius", "The radius of /brush paint."),
        density: f64 = Or(Decimal(0.0, 100.0), "100"),
        action: Action = Required(OneAction),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["paint"], "souledit.brush.paint", "brush.paint", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        act(call, target, (input.shape, input.radius), Some(input.density), input.action)
    },
);
