//! The ellipse test along one axis, shared by the round shapes.
//!
//! Everything counts in half blocks: the middle of a body between two blocks is then a whole
//! number, and so are both axes of a body that fills a box. The test
//! `(dx/rx)² + (dy/ry)² + (dz/rz)² ≤ 1` is multiplied by `rx²`, so spheres compute with whole
//! numbers only and are exact.

use super::rows::{sampled, span};
use super::selection::SelectionError;
use super::sides::Sides;
use crate::common::pos::BlockBox;

/// A round body along one axis, in half blocks.
#[derive(Clone, Copy, Debug)]
pub(super) struct Axis {
    middle: i64,
    /// Half a block more than the distance of the last block.
    radius: f64,
}

impl Axis {
    /// Blocks whose centre is at most `radius` + 0.5 from that of the block `center`. Radii below
    /// 0 and those that are no number count as 0.
    pub fn around(center: i32, radius: f64) -> Self {
        Self {
            middle: i64::from(center) * 2,
            radius: radius.clamp(0.0, f64::from(u32::MAX)).max(0.0) * 2.0 + 1.0,
        }
    }

    /// The blocks from `low` to `high`.
    pub fn between(low: i32, high: i32) -> Self {
        Self {
            middle: i64::from(low) + i64::from(high),
            radius: f64::from(high.abs_diff(low)) + 1.0,
        }
    }

    /// The first and last block.
    pub fn ends(&self) -> (i32, i32) {
        let (low, high) = self.reach(self.radius);
        let within = |n: i64| n.clamp(i32::MIN.into(), i32::MAX.into());
        #[allow(clippy::cast_possible_truncation, reason = "clamped")]
        (within(low) as i32, within(high) as i32)
    }

    /// The largest square of a distance along this axis. The tiny addition keeps blocks exactly
    /// on the edge that the rounding of a [`weight`](Self::weight) would lose; it is too small to
    /// reach the next whole number.
    pub fn limit(&self) -> f64 {
        self.radius * self.radius * (1.0 + 2.0 * f64::EPSILON)
    }

    /// The factor that turns squares along `self` into squares along `other`.
    pub fn weight(&self, other: &Self) -> f64 {
        let ratio = other.radius / self.radius;
        ratio * ratio
    }

    /// The middle and the half axis in blocks, for drawing.
    #[allow(clippy::cast_precision_loss, reason = "below 2^34")]
    pub fn drawn(&self) -> (f64, f64) {
        (f64::midpoint(self.middle as f64, 1.0), self.radius / 2.0)
    }

    /// The squares of the distances of 16 blocks from `first` on, times `weight`.
    pub fn squares(&self, first: i64, weight: f64) -> [f64; 16] {
        std::array::from_fn(|i| self.square(first + i64::try_from(i).unwrap_or(0)) * weight)
    }

    #[allow(clippy::cast_precision_loss, reason = "below 2^34")]
    fn square(&self, block: i64) -> f64 {
        let distance = (block * 2 - self.middle) as f64;
        distance * distance
    }

    /// The first and last block at most `distance` away.
    #[allow(clippy::cast_possible_truncation, reason = "below 2^34")]
    fn reach(&self, distance: f64) -> (i64, i64) {
        let distance = distance as i64;
        (
            (self.middle - distance + 1) >> 1,
            (self.middle + distance) >> 1,
        )
    }

    /// The first and last block whose square is at most `rest`; the last one may come first when
    /// there is none.
    pub fn within(&self, rest: f64) -> Option<(i64, i64)> {
        (rest >= 0.0).then(|| self.reach(rest.sqrt()))
    }

    /// The blocks of the row starting at `first` whose square is at most `rest`.
    pub fn row(&self, rest: f64, first: i64) -> u16 {
        if rest < 0.0 {
            return 0;
        }
        let (low, high) = self.reach(rest.sqrt());
        span(low - first, high - first)
    }

    /// How many blocks have a square of at most `rest`.
    pub fn count(&self, rest: f64) -> u64 {
        if rest < 0.0 {
            return 0;
        }
        let (low, high) = self.reach(rest.sqrt());
        (high - low + 1).max(0).unsigned_abs()
    }

    /// The squares of all blocks with how often each occurs. Beyond `steps` blocks on one side,
    /// neighbours are joined.
    pub fn all_squares(&self, steps: i64) -> impl Iterator<Item = (f64, u64)> + Clone + use<> {
        let axis = *self;
        let central = self.middle % 2 == 0;
        let first = (self.middle >> 1) + 1;
        let (_, last) = self.reach(self.radius);
        central
            .then_some((0.0, 1))
            .into_iter()
            .chain(sampled(first, last, steps).map(move |(at, n)| (axis.square(at), n * 2)))
    }
}

/// The smallest and the largest of 16 numbers.
pub(super) fn extremes(numbers: &[f64; 16]) -> (f64, f64) {
    numbers.iter().fold((f64::INFINITY, 0.0), |(min, max), &n| {
        (n.min(min), n.max(max))
    })
}

/// The box grown evenly on both sides of the given axes until it holds the point `at`.
pub(super) fn grown_to(
    area: &BlockBox,
    at: [i32; 3],
    axes: [bool; 3],
) -> Result<BlockBox, SelectionError> {
    let (min, max) = (area.min(), area.max());
    let ends = [(min.x, max.x), (min.y, max.y), (min.z, max.z)];
    let mut sides = Sides::default();
    for (axis, (low, high)) in ends.into_iter().enumerate() {
        let [low, high, at] = [low, high, at[axis]].map(i64::from);
        let missing = |by: i64| i32::try_from(by.max(0)).map_err(|_| SelectionError::TooFar);
        let (below, above) = (missing(low - at)?, missing(at - high)?);
        (sides.low[axis], sides.high[axis]) = if axes[axis] {
            (below.max(above), below.max(above))
        } else {
            (below, above)
        };
    }
    sides.apply(area)
}
