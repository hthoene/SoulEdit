//! `/brush erode`: wears the terrain around the target away.

use soulkit::arguments;
use soulkit::command::Preset;
use soulkit::command::kind::SIZE;

use super::morph::{morph, pass};
use super::{Brush, binds};
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-erode-radius", "The radius of /brush erode."),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["erode"], "souledit.brush.erode", "brush.erode", Input::PARAMS),
    |given, call, target| {
        let radius = Input::read(given)?.radius;
        morph(call, target, radius, (pass(2, 1), pass(5, 1)))
    },
);
