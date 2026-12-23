//! Growing and shrinking by moving sides.

use super::selection::SelectionError;
use crate::common::pos::{BlockBox, BlockPos};

/// How many blocks each side of a region moves outwards; negative numbers move it inwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sides {
    /// The sides towards lower x, y and z.
    pub low: [i32; 3],
    /// The sides towards higher x, y and z.
    pub high: [i32; 3],
}

/// The axes a change applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Along {
    /// All three.
    All,
    /// x and z.
    Horizontal,
    /// Only y.
    Vertical,
}

impl Sides {
    /// Moves the side in direction `towards` (x, y, z; only the signs count) outwards by `amount`
    /// and the opposite one by `reverse`. A diagonal moves the sides of each of its axes.
    pub fn expand(towards: [i32; 3], amount: i32, reverse: i32) -> Self {
        let mut sides = Self::default();
        for (axis, direction) in towards.into_iter().enumerate() {
            (sides.low[axis], sides.high[axis]) = match direction.signum() {
                1 => (reverse, amount),
                -1 => (amount, reverse),
                _ => (0, 0),
            };
        }
        sides
    }

    /// Moves the side opposite to `towards` in that direction by `amount`, and the other one
    /// against it by `reverse`.
    pub fn contract(towards: [i32; 3], amount: i32, reverse: i32) -> Self {
        Self::expand(
            towards.map(i32::saturating_neg),
            amount.saturating_neg(),
            reverse.saturating_neg(),
        )
    }

    /// Moves all sides along some axes outwards.
    pub const fn outset(amount: i32, along: Along) -> Self {
        let by = match along {
            Along::All => [amount; 3],
            Along::Horizontal => [amount, 0, amount],
            Along::Vertical => [0, amount, 0],
        };
        Self { low: by, high: by }
    }

    /// Moves top and bottom of `area` to the given heights.
    pub const fn to_heights(area: &BlockBox, low: i32, high: i32) -> Self {
        Self {
            low: [0, area.min().y.saturating_sub(low), 0],
            high: [0, high.saturating_sub(area.max().y), 0],
        }
    }

    /// Whether opposite sides move alike on `axis`.
    pub(super) const fn is_even(&self, axis: usize) -> bool {
        self.low[axis] == self.high[axis]
    }

    /// The box with its sides moved.
    pub fn apply(&self, area: &BlockBox) -> Result<BlockBox, SelectionError> {
        let far = SelectionError::TooFar;
        let low = |at: i32, axis: usize| at.checked_sub(self.low[axis]).ok_or(far);
        let high = |at: i32, axis: usize| at.checked_add(self.high[axis]).ok_or(far);
        let (min, max) = (area.min(), area.max());
        let min = BlockPos::new(low(min.x, 0)?, low(min.y, 1)?, low(min.z, 2)?);
        let max = BlockPos::new(high(max.x, 0)?, high(max.y, 1)?, high(max.z, 2)?);
        if min.x > max.x || min.y > max.y || min.z > max.z {
            return Err(SelectionError::TooSmall);
        }
        Ok(BlockBox::new(min, max))
    }
}
