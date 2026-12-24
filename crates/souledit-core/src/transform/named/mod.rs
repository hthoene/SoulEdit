//! Transforms with their names. A new one is a file here and its name in this list. What it needs is where
//! the changes of a box land, where those in a box come from, and how a chunk is filled.

use super::TransformPlan;
use crate::common::pos::{BlockBox, BlockPos};

crate::parse::named! {
    TransformPlan:
    offset,
    spread,
    rotate,
    scale,
    pattern,
    linear,
    linear3d,
}

/// A coordinate that is moved, as far as the numbers go.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a cast to a smaller number stops at its limits"
)]
fn clamped(at: f64) -> i32 {
    at as i32
}

/// The box between two corners of which only the numbers are known.
fn between(low: [i32; 3], high: [i32; 3]) -> BlockBox {
    let [low, high] = [low, high].map(|[x, y, z]| BlockPos::new(x, y, z));
    BlockBox::new(low, high)
}

/// The corners of a box as numbers.
const fn corners(of: &BlockBox) -> [[i32; 3]; 2] {
    let (min, max) = (of.min(), of.max());
    [[min.x, min.y, min.z], [max.x, max.y, max.z]]
}
