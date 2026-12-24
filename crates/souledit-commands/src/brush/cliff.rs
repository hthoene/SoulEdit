//! `/brush cliff`: brings the terrain to the height of the target, with a steep edge.

use super::flatten::{Input, level};
use super::{Brush, binds};

pub const BRUSH: Brush = Brush::new(
    binds(&["cliff"], "souledit.brush.cliff", "brush.cliff", Input::PARAMS),
    |given, call, target| level(given, call, target, |distance| f64::from(distance <= 1.0)),
)
.with_files(Input::wanted);
