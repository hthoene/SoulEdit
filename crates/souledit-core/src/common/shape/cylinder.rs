//! Upright cylinders.

use std::sync::Arc;

use super::outline::{Line, prism, ring};
use super::round::{Axis, extremes, grown_to};
use super::rows::{first_block, layers};
use super::selection::{Click, Select, SelectionError, middle, put, shift_box};
use super::{Region, Shape, Sides};
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::BlockSet;

/// Up to this radius along z the volume is exact.
const EXACT_RADIUS: i64 = 1 << 16;

/// The blocks whose centres lie in an ellipse on x and z, over a range of heights.
#[derive(Clone, Copy, Debug)]
pub struct Cylinder {
    x: Axis,
    z: Axis,
    low: i32,
    high: i32,
}

impl Cylinder {
    /// Around the column of `center`, from its height to the height `end`, above or below. A
    /// radius (x, z) covers the blocks up to that distance; half a block is added, so 0 is one
    /// block.
    pub fn new(center: BlockPos, radii: [f64; 2], end: i32) -> Self {
        Self {
            x: Axis::around(center.x, radii[0]),
            z: Axis::around(center.z, radii[1]),
            low: center.y.min(end),
            high: center.y.max(end),
        }
    }

    /// The largest one in a box.
    pub fn inside(area: &BlockBox) -> Self {
        let (min, max) = (area.min(), area.max());
        Self {
            x: Axis::between(min.x, max.x),
            z: Axis::between(min.z, max.z),
            low: min.y,
            high: max.y,
        }
    }
}

impl Shape for Cylinder {
    fn bounds(&self) -> BlockBox {
        let (x, z) = (self.x.ends(), self.z.ends());
        BlockBox::new(
            BlockPos::new(x.0, self.low, z.0),
            BlockPos::new(x.1, self.high, z.1),
        )
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        if section.y < self.low >> 4 || section.y > self.high >> 4 {
            return BlockSet::EMPTY;
        }
        let first = first_block(section);
        let limit = self.x.limit();
        let xs = self.x.squares(first[0], 1.0);
        let zs = self.z.squares(first[2], self.z.weight(&self.x));
        let ((near_x, far_x), (near_z, far_z)) = (extremes(&xs), extremes(&zs));
        if near_x + near_z > limit {
            return BlockSet::EMPTY;
        }
        let rows = if far_x + far_z <= limit {
            [u16::MAX; 16]
        } else {
            zs.map(|z| self.x.row(limit - z, first[0]))
        };
        layers(section, &rows, self.low, self.high)
    }
}

impl Region for Cylinder {
    fn volume(&self) -> u64 {
        let (limit, weight) = (self.x.limit(), self.z.weight(&self.x));
        let layer = self
            .z
            .all_squares(EXACT_RADIUS)
            .fold(0_u64, |sum, (z, rows)| {
                sum.saturating_add(self.x.count(limit - z * weight) * rows)
            });
        layer.saturating_mul(u64::from(self.high.abs_diff(self.low)) + 1)
    }

    fn outline(&self) -> Vec<Line> {
        let ((x, rx), (z, rz)) = (self.x.drawn(), self.z.drawn());
        let corners: Vec<_> = ring([x, z], [rx, 0.0], [0.0, rz]).collect();
        prism(&corners, f64::from(self.low), f64::from(self.high) + 1.0, 4)
    }
}

/// The box a cylinder fills; `None` before the first click.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CylinderSelection(pub Option<BlockBox>);

impl Select for CylinderSelection {
    fn first(&mut self, pos: BlockPos) -> Click {
        put(&mut self.0, Some(BlockBox::new(pos, pos)))
    }

    fn second(&mut self, pos: BlockPos, _max_points: usize) -> Result<Click, SelectionError> {
        let area = self.0.ok_or(SelectionError::MissingCenter)?;
        let grown = grown_to(&area, [pos.x, pos.y, pos.z], [true, false, true])?;
        Ok(put(&mut self.0, Some(grown)))
    }

    fn points(&self) -> Vec<BlockPos> {
        self.0.iter().map(middle).collect()
    }

    fn region(&self) -> Result<Arc<dyn Region>, SelectionError> {
        let area = self.0.ok_or(SelectionError::MissingCenter)?;
        Ok(Arc::new(Cylinder::inside(&area)))
    }

    fn resize(&mut self, sides: &Sides) -> Result<(), SelectionError> {
        let area = self.0.ok_or(SelectionError::MissingCenter)?;
        if !(sides.is_even(0) && sides.is_even(2)) {
            return Err(SelectionError::OnlyBothSides);
        }
        self.0 = Some(sides.apply(&area)?);
        Ok(())
    }

    fn shift(&mut self, by: [i32; 3]) -> Result<(), SelectionError> {
        shift_box(self.0.as_mut().ok_or(SelectionError::MissingCenter)?, by)
    }

    fn filling(area: BlockBox, is_box: bool) -> Option<Self> {
        is_box.then_some(Self(Some(area)))
    }
}
