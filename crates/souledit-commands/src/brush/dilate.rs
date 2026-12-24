//! `/brush dilate`: lets the terrain around the target grow.

use soulkit::arguments;
use soulkit::command::Preset;
use soulkit::command::kind::SIZE;

use super::morph::{morph, pass};
use super::{Brush, binds};
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-dilate-radius", "The radius of /brush dilate."),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["dilate"], "souledit.brush.dilate", "brush.dilate", Input::PARAMS),
    |given, call, target| {
        let radius = Input::read(given)?.radius;
        morph(call, target, radius, (pass(5, 1), pass(2, 1)))
    },
);
