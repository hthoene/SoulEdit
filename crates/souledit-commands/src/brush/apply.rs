//! `/brush apply`: does something to all blocks around the target.

use soulkit::arguments;
use soulkit::command::kind::SIZE;
use soulkit::command::{Preset, Required};

use super::action::{Action, OneAction, act};
use super::shape::{BrushShape, SHAPE};
use super::{Brush, binds};
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        shape: BrushShape = Required(SHAPE),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-apply-radius", "The radius of /brush apply."),
        action: Action = Required(OneAction),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["apply"], "souledit.brush.apply", "brush.apply", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        act(call, target, (input.shape, input.radius), None, input.action)
    },
);
