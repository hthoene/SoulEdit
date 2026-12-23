//! `/brush erode`: wears the terrain around the target away.

use super::morph::{morph, pass};
use super::{Brush, binds};
use crate::common::args::{Or, arguments};
use crate::common::kind::SIZE;

arguments! {
    struct Input {
        radius: f64 = Or(SIZE, "5"),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["erode"], "souledit.brush.erode", "brush.erode", Input::PARAMS),
    |given, call, target| {
        let radius = Input::read(given)?.radius;
        morph(call, target, radius, (pass(2, 1), pass(5, 1)))
    },
);
