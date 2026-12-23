//! Polygons seen from above, over a range of heights.

use std::sync::Arc;

use soulkit::polygon::{self, Row};

use super::outline::{Line, prism};
use super::rows::{layers, sampled};
use super::selection::{Click, Select, SelectionError, put};
use super::{Region, Shape, Sides};
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::BlockSet;

/// Up to this many blocks along z the volume is exact.
const EXACT_ROWS: i64 = 1 << 14;

/// The columns of a [ground plan](polygon::Polygon) between two heights.
#[derive(Clone, Debug)]
pub struct Polygon {
    plan: polygon::Polygon,
    bounds: BlockBox,
}

impl Polygon {
    /// The polygon with these corners (x, z) in order, closed from the last to the first, between
    /// two heights. `None` without a corner.
    pub fn new(corners: &[[i32; 2]], heights: [i32; 2]) -> Option<Self> {
        let plan = polygon::Polygon::new(corners)?;
        let point = |[x, z]: [i32; 2], y| BlockPos::new(x, y, z);
        let bounds = BlockBox::new(point(plan.min(), heights[0]), point(plan.max(), heights[1]));
        Some(Self { plan, bounds })
    }
}

impl Shape for Polygon {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        if self.bounds.intersection(&section.bounds()).is_none() {
            return BlockSet::EMPTY;
        }
        let columns = self.plan.chunk(section.chunk());
        layers(section, &columns, self.bounds.min().y, self.bounds.max().y)
    }
}

impl Region for Polygon {
    fn volume(&self) -> u64 {
        let (min, max) = (self.bounds.min(), self.bounds.max());
        let mut row = Row::default();
        let layer = sampled(min.z.into(), max.z.into(), EXACT_ROWS).fold(0_u64, |sum, (z, n)| {
            // The rows come from between two numbers of 32 bits.
            let pieces = self.plan.row(i32::try_from(z).unwrap_or(max.z), &mut row);
            let count: u64 = pieces.iter().map(|[a, b]| (b - a).unsigned_abs() + 1).sum();
            sum.saturating_add(count * n)
        });
        layer.saturating_mul(u64::from(max.y.abs_diff(min.y)) + 1)
    }

    fn outline(&self) -> Vec<Line> {
        let corners: Vec<_> = self
            .plan
            .corners()
            .iter()
            .map(|corner| corner.map(|n| f64::from(n) + 0.5))
            .collect();
        let (low, high) = (self.bounds.min().y, self.bounds.max().y);
        prism(&corners, f64::from(low), f64::from(high) + 1.0, 1)
    }
}

/// The corners of a polygon in the order of the clicks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PolygonSelection {
    /// x and z of each corner.
    pub corners: Vec<[i32; 2]>,
    /// The lowest and the highest block.
    pub heights: [i32; 2],
}

impl PolygonSelection {
    /// Fewer corners have no area.
    const MIN_CORNERS: usize = 3;

    fn check(&self) -> Result<(), SelectionError> {
        if self.corners.len() < Self::MIN_CORNERS {
            return Err(SelectionError::MissingPoints {
                placed: self.corners.len(),
                needed: Self::MIN_CORNERS,
            });
        }
        Ok(())
    }

    fn move_heights(&mut self, sides: &Sides) -> Result<(), SelectionError> {
        let [low, high] = self.heights.map(|y| BlockPos::new(0, y, 0));
        let moved = sides.apply(&BlockBox::new(low, high))?;
        self.heights = [moved.min().y, moved.max().y];
        Ok(())
    }
}

impl Select for PolygonSelection {
    fn first(&mut self, pos: BlockPos) -> Click {
        let start = Self {
            corners: vec![[pos.x, pos.z]],
            heights: [pos.y; 2],
        };
        put(self, start)
    }

    fn second(&mut self, pos: BlockPos, max_points: usize) -> Result<Click, SelectionError> {
        if self.corners.is_empty() {
            return Ok(self.first(pos));
        }
        let corner = [pos.x, pos.z];
        let is_new = self.corners.last() != Some(&corner);
        if is_new && self.corners.len() >= max_points {
            return Err(SelectionError::TooManyPoints { limit: max_points });
        }
        if is_new {
            self.corners.push(corner);
        }
        let [low, high] = self.heights;
        let grown = put(&mut self.heights, [low.min(pos.y), high.max(pos.y)]);
        Ok(if is_new { Click::Changed } else { grown })
    }

    fn points(&self) -> Vec<BlockPos> {
        let low = self.heights[0];
        let point = |&[x, z]: &[i32; 2]| BlockPos::new(x, low, z);
        self.corners.iter().map(point).collect()
    }

    fn region(&self) -> Result<Arc<dyn Region>, SelectionError> {
        self.check()?;
        let missing = SelectionError::MissingFirst;
        Ok(Arc::new(
            Polygon::new(&self.corners, self.heights).ok_or(missing)?,
        ))
    }

    fn resize(&mut self, sides: &Sides) -> Result<(), SelectionError> {
        self.check()?;
        if [0, 2]
            .iter()
            .any(|&i| sides.low[i] != 0 || sides.high[i] != 0)
        {
            return Err(SelectionError::OnlyUpAndDown);
        }
        self.move_heights(sides)
    }

    fn shift(&mut self, by: [i32; 3]) -> Result<(), SelectionError> {
        self.check()?;
        let far = SelectionError::TooFar;
        let moved = |[x, z]: &[i32; 2]| Some([x.checked_add(by[0])?, z.checked_add(by[2])?]);
        let corners: Option<Vec<_>> = self.corners.iter().map(moved).collect();
        let corners = corners.ok_or(far)?;
        let [low, high] = self.heights.map(|y| y.checked_add(by[1]).ok_or(far));
        (self.heights, self.corners) = ([low?, high?], corners);
        Ok(())
    }

    fn filling(area: BlockBox, is_box: bool) -> Option<Self> {
        let (min, max) = (area.min(), area.max());
        is_box.then(|| Self {
            corners: vec![
                [min.x, min.z],
                [max.x, min.z],
                [max.x, max.z],
                [min.x, max.z],
            ],
            heights: [min.y, max.y],
        })
    }
}
