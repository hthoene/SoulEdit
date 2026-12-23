//! Boxes between two corners.

use std::sync::Arc;

use super::outline::{Line, prism};
use super::selection::{Click, Select, SelectionError, moved, put};
use super::{Region, Shape, Sides};
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::BlockSet;

impl Shape for BlockBox {
    fn bounds(&self) -> BlockBox {
        *self
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let whole = section.bounds();
        if self.contains(whole.min()) && self.contains(whole.max()) {
            return BlockSet::FULL;
        }
        BlockSet::from_box(section, self)
    }
}

impl Region for BlockBox {
    fn volume(&self) -> u64 {
        Self::volume(self)
    }

    fn outline(&self) -> Vec<Line> {
        let [x, y, z] = [self.min().x, self.min().y, self.min().z].map(f64::from);
        let [ex, ey, ez] = [self.max().x, self.max().y, self.max().z].map(|n| f64::from(n) + 1.0);
        prism(&[[x, z], [ex, z], [ex, ez], [x, ez]], y, ey, 1)
    }
}

/// Two corners in any order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CuboidSelection {
    /// The corner of the first click.
    pub first: Option<BlockPos>,
    /// The corner of the second click.
    pub second: Option<BlockPos>,
}

impl CuboidSelection {
    /// The box between the corners.
    pub fn area(&self) -> Result<BlockBox, SelectionError> {
        let first = self.first.ok_or(SelectionError::MissingFirst)?;
        let second = self.second.ok_or(SelectionError::MissingSecond)?;
        Ok(BlockBox::new(first, second))
    }
}

impl From<BlockBox> for CuboidSelection {
    fn from(area: BlockBox) -> Self {
        Self {
            first: Some(area.min()),
            second: Some(area.max()),
        }
    }
}

impl Select for CuboidSelection {
    fn first(&mut self, pos: BlockPos) -> Click {
        put(&mut self.first, Some(pos))
    }

    fn second(&mut self, pos: BlockPos, _max_points: usize) -> Result<Click, SelectionError> {
        Ok(put(&mut self.second, Some(pos)))
    }

    fn points(&self) -> Vec<BlockPos> {
        [self.first, self.second].into_iter().flatten().collect()
    }

    fn region(&self) -> Result<Arc<dyn Region>, SelectionError> {
        Ok(Arc::new(self.area()?))
    }

    fn resize(&mut self, sides: &Sides) -> Result<(), SelectionError> {
        let first = self.first.ok_or(SelectionError::MissingFirst)?;
        let second = self.second.ok_or(SelectionError::MissingSecond)?;
        let area = sides.apply(&BlockBox::new(first, second))?;
        let (min, max) = (area.min(), area.max());
        // Each corner stays on its side of the box.
        let along = |first: i32, second: i32, min: i32, max: i32| {
            if first > second {
                (max, min)
            } else {
                (min, max)
            }
        };
        let x = along(first.x, second.x, min.x, max.x);
        let y = along(first.y, second.y, min.y, max.y);
        let z = along(first.z, second.z, min.z, max.z);
        self.first = Some(BlockPos::new(x.0, y.0, z.0));
        self.second = Some(BlockPos::new(x.1, y.1, z.1));
        Ok(())
    }

    fn shift(&mut self, by: [i32; 3]) -> Result<(), SelectionError> {
        let area = self.area()?;
        moved(area.min(), by).and(moved(area.max(), by))?;
        for corner in [&mut self.first, &mut self.second].into_iter().flatten() {
            *corner = corner.offset(by);
        }
        Ok(())
    }

    fn is_box(&self) -> bool {
        true
    }

    fn filling(area: BlockBox, _is_box: bool) -> Option<Self> {
        Some(area.into())
    }
}
