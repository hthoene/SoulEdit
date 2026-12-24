//! `/brush apply`: does something to all blocks around the target.

use soulkit::arguments;
use soulkit::command::kind::SIZE;
use soulkit::command::{Or, Required};

use super::action::{Action, OneAction, act};
use super::shape::{BrushShape, SHAPE};
use super::{Brush, binds};
use crate::SoulEdit;

arguments! {
    struct Input for SoulEdit {
        shape: BrushShape = Required(SHAPE),
        radius: f64 = Or(SIZE, "5"),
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
