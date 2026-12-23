//! `/brush dilate`: lets the terrain around the target grow.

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
    binds(&["dilate"], "souledit.brush.dilate", "brush.dilate", Input::PARAMS),
    |given, call, target| {
        let radius = Input::read(given)?.radius;
        morph(call, target, radius, (pass(5, 1), pass(2, 1)))
    },
);
