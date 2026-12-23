//! The coordinates an expression calculates with.

use crate::common::pos::{BlockBox, BlockPos};

/// How the `x`, `y` and `z` of an expression belong to the blocks of the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Space {
    origin: [f64; 3],
    /// Blocks per 1, for each axis.
    unit: [f64; 3],
}

fn coordinates(at: BlockPos) -> [f64; 3] {
    [at.x, at.y, at.z].map(f64::from)
}

fn middle(area: &BlockBox) -> [f64; 3] {
    let (min, max) = (coordinates(area.min()), coordinates(area.max()));
    [0, 1, 2].map(|axis| f64::midpoint(min[axis], max[axis]))
}

impl Space {
    /// The coordinates of the world.
    pub const WORLD: Self = Self {
        origin: [0.0; 3],
        unit: [1.0; 3],
    };

    /// Blocks counted from `origin`.
    pub fn around(origin: BlockPos) -> Self {
        Self {
            origin: coordinates(origin),
            ..Self::WORLD
        }
    }

    /// Blocks counted from the middle of a box, which may lie between two blocks.
    pub fn centered(area: &BlockBox) -> Self {
        Self {
            origin: middle(area),
            ..Self::WORLD
        }
    }

    /// From -1 at the lowest block of a box to 1 at the highest, for each axis. Along an axis of
    /// one block all is 0.
    pub fn filling(area: &BlockBox) -> Self {
        let (origin, max) = (middle(area), coordinates(area.max()));
        let half = [0, 1, 2].map(|axis| max[axis] - origin[axis]);
        Self {
            origin,
            unit: half.map(|half| if half == 0.0 { 1.0 } else { half }),
        }
    }

    /// The coordinates of a block.
    pub fn of(&self, at: BlockPos) -> [f64; 3] {
        let at = coordinates(at);
        [0, 1, 2].map(|axis| (at[axis] - self.origin[axis]) / self.unit[axis])
    }

    /// The nearest block to some coordinates; stops at the edge of the number range.
    pub fn block(&self, at: [f64; 3]) -> BlockPos {
        nearest([0, 1, 2].map(|axis| at[axis] * self.unit[axis] + self.origin[axis]))
    }

    /// The nearest block to one that lies `by` away from `at`.
    pub(super) fn step(&self, at: BlockPos, by: [f64; 3]) -> BlockPos {
        let from = coordinates(at);
        nearest([0, 1, 2].map(|axis| from[axis] + by[axis] * self.unit[axis]))
    }

    /// The most blocks a step of at most `by` can go along any axis.
    pub(super) fn blocks(&self, by: [f64; 3]) -> f64 {
        let blocks = [0, 1, 2].map(|axis| (by[axis] * self.unit[axis]).abs().ceil());
        blocks.into_iter().fold(0.0, f64::max)
    }
}

/// The block nearest to a place in the world.
pub(super) fn nearest(at: [f64; 3]) -> BlockPos {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a cast to a smaller number stops at its limits"
    )]
    let [x, y, z] = at.map(|v| (v + 0.5).floor() as i32);
    BlockPos::new(x, y, z)
}
