//! Polygons seen from above, over a range of heights.

use std::sync::Arc;

use super::outline::{Line, prism};
use super::rows::{first_block, layers, sampled, span};
use super::selection::{Click, Select, SelectionError, put};
use super::{Region, Shape, Sides};
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::BlockSet;

/// Up to this many blocks along z the volume is exact.
const EXACT_ROWS: i64 = 1 << 14;
/// Coordinates further out are moved here. No world reaches that far, and the products of two
/// distances stay in 64 bits.
const EDGE: i32 = 1 << 26;

/// The columns whose centres lie in a polygon or on its edge. Where edges cross, areas inside an
/// even number of loops are outside.
#[derive(Clone, Debug)]
pub struct Polygon {
    corners: Vec<[i32; 2]>,
    edges: Vec<Edge>,
    bounds: BlockBox,
}

/// An edge from (x, z) on, towards higher z or along x.
#[derive(Clone, Copy, Debug)]
struct Edge {
    x: i64,
    z: i64,
    dx: i64,
    dz: i64,
}

/// What an edge does to a row of blocks.
enum Crossing {
    /// The blocks from the first number on change sides. If the edge meets the centre of a
    /// block, it is the second.
    Flip(i64, Option<i64>),
    /// The blocks between both numbers lie on the edge.
    Touch(i64, i64),
}

impl Edge {
    fn new([ax, az]: [i32; 2], [bx, bz]: [i32; 2]) -> Self {
        let ((x, z), (ex, ez)) = if (az, ax) <= (bz, bx) {
            ((ax, az), (bx, bz))
        } else {
            ((bx, bz), (ax, az))
        };
        let [x, z, ex, ez] = [x, z, ex, ez].map(i64::from);
        Self {
            x,
            z,
            dx: ex - x,
            dz: ez - z,
        }
    }

    /// The crossing with the row at `z`, which must lie between its ends. The upper end only
    /// touches, so that a corner between two edges is crossed once.
    fn crossing(&self, z: i64) -> Crossing {
        if self.dz == 0 {
            return Crossing::Touch(self.x, self.x + self.dx);
        }
        let along = self.dx * (z - self.z);
        let x = self.x + along.div_euclid(self.dz);
        if z == self.z + self.dz {
            return Crossing::Touch(x, x);
        }
        Crossing::Flip(x + 1, (along.rem_euclid(self.dz) == 0).then_some(x))
    }
}

impl Polygon {
    /// The polygon with these corners (x, z) in order, closed from the last to the first, between
    /// two heights. `None` without a corner.
    pub fn new(corners: &[[i32; 2]], heights: [i32; 2]) -> Option<Self> {
        let corners: Vec<_> = corners
            .iter()
            .map(|corner| corner.map(|n| n.clamp(-EDGE, EDGE)))
            .collect();
        let point = |[x, z]: [i32; 2], y| BlockPos::new(x, y, z);
        let start = *corners.first()?;
        let bounds = corners.iter().fold(
            BlockBox::new(point(start, heights[0]), point(start, heights[1])),
            |bounds, &corner| {
                let corner = point(corner, heights[0]);
                bounds.union(&BlockBox::new(corner, corner))
            },
        );
        let next = corners.iter().cycle().skip(1);
        let edges = corners.iter().zip(next).map(|(&a, &b)| Edge::new(a, b));
        Some(Self {
            edges: edges.collect(),
            corners,
            bounds,
        })
    }

    /// The blocks of the row at `z`. The lists are only there to be used again.
    fn count_row(&self, z: i64, flips: &mut Vec<i64>, spans: &mut Vec<(i64, i64)>) -> u64 {
        flips.clear();
        spans.clear();
        for edge in &self.edges {
            if !(edge.z..=edge.z + edge.dz).contains(&z) {
                continue;
            }
            match edge.crossing(z) {
                Crossing::Flip(from, on) => {
                    flips.push(from);
                    spans.extend(on.map(|x| (x, x)));
                }
                Crossing::Touch(from, to) => spans.push((from, to)),
            }
        }
        flips.sort_unstable();
        spans.extend(flips.as_chunks::<2>().0.iter().map(|&[a, b]| (a, b - 1)));
        spans.sort_unstable();
        let mut counted = i64::MIN;
        let mut count = 0;
        for &(from, to) in spans.iter() {
            let from = from.max(counted);
            if to >= from {
                count += (to - from + 1).unsigned_abs();
                counted = to + 1;
            }
        }
        count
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
        let [first_x, _, first_z] = first_block(section);
        let mut inside = [0_u16; 16];
        let mut touched = [0_u16; 16];
        for edge in &self.edges {
            let rows = edge.z.max(first_z)..=(edge.z + edge.dz).min(first_z + 15);
            // Edges further east than the section change nothing in it.
            if rows.is_empty() || edge.x.min(edge.x + edge.dx) > first_x + 15 {
                continue;
            }
            for z in rows {
                let row = usize::try_from(z - first_z).unwrap_or(0) & 15;
                match edge.crossing(z) {
                    Crossing::Flip(from, on) => {
                        inside[row] ^= span(from - first_x, 15);
                        if let Some(x) = on {
                            touched[row] |= span(x - first_x, x - first_x);
                        }
                    }
                    Crossing::Touch(from, to) => {
                        touched[row] |= span(from - first_x, to - first_x);
                    }
                }
            }
        }
        for (inside, touched) in inside.iter_mut().zip(touched) {
            *inside |= touched;
        }
        layers(section, &inside, self.bounds.min().y, self.bounds.max().y)
    }
}

impl Region for Polygon {
    fn volume(&self) -> u64 {
        let (min, max) = (self.bounds.min(), self.bounds.max());
        let (mut flips, mut spans) = (Vec::new(), Vec::new());
        let layer = sampled(min.z.into(), max.z.into(), EXACT_ROWS).fold(0_u64, |sum, (z, n)| {
            sum.saturating_add(self.count_row(z, &mut flips, &mut spans) * n)
        });
        layer.saturating_mul(u64::from(max.y.abs_diff(min.y)) + 1)
    }

    fn outline(&self) -> Vec<Line> {
        let corners: Vec<_> = self
            .corners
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
