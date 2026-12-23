//! `/brush lower`: moves the blocks around the target down by one.

use super::raise::{PARAMS, lift};
use super::{Brush, binds};

pub const BRUSH: Brush = Brush::new(
    binds(&["lower"], "souledit.brush.lower", "brush.lower", PARAMS),
    |given, call, target| lift(given, call, target, -1),
);
