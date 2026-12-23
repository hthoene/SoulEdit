//! Ellipsoids.

use std::sync::Arc;

use super::outline::{Line, ring_lines};
use super::round::{Axis, extremes, grown_to};
use super::rows::first_block;
use super::selection::{Click, Select, SelectionError, middle, put, shift_box};
use super::{Region, Shape, Sides};
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::BlockSet;

/// Up to this radius along y and z the volume is exact.
const EXACT_RADIUS: i64 = 512;

/// The blocks whose centres lie in an ellipsoid.
#[derive(Clone, Copy, Debug)]
pub struct Ellipsoid {
    x: Axis,
    y: Axis,
    z: Axis,
}

impl Ellipsoid {
    /// Around the block `center`. A radius (x, y, z) covers the blocks up to that distance; half a
    /// block is added, so 0 is one block.
    pub fn new(center: BlockPos, radii: [f64; 3]) -> Self {
        Self {
            x: Axis::around(center.x, radii[0]),
            y: Axis::around(center.y, radii[1]),
            z: Axis::around(center.z, radii[2]),
        }
    }

    /// The largest one in a box.
    pub fn inside(area: &BlockBox) -> Self {
        let (min, max) = (area.min(), area.max());
        Self {
            x: Axis::between(min.x, max.x),
            y: Axis::between(min.y, max.y),
            z: Axis::between(min.z, max.z),
        }
    }
}

impl Shape for Ellipsoid {
    fn bounds(&self) -> BlockBox {
        let [x, y, z] = [self.x, self.y, self.z].map(|axis| axis.ends());
        BlockBox::new(BlockPos::new(x.0, y.0, z.0), BlockPos::new(x.1, y.1, z.1))
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let first = first_block(section);
        let limit = self.x.limit();
        let xs = self.x.squares(first[0], 1.0);
        let ys = self.y.squares(first[1], self.y.weight(&self.x));
        let zs = self.z.squares(first[2], self.z.weight(&self.x));
        let (near, far) = [&xs, &ys, &zs]
            .map(extremes)
            .iter()
            .fold((0.0, 0.0), |(near, far), (min, max)| {
                (near + min, far + max)
            });
        if near > limit {
            return BlockSet::EMPTY;
        }
        if far <= limit {
            return BlockSet::FULL;
        }
        let mut words = [0; 64];
        for (layer, y) in words.as_chunks_mut::<4>().0.iter_mut().zip(ys) {
            for (word, zs) in layer.iter_mut().zip(zs.as_chunks::<4>().0) {
                let [a, b, c, d] = zs.map(|z| u64::from(self.x.row(limit - y - z, first[0])));
                *word = a | b << 16 | c << 32 | d << 48;
            }
        }
        BlockSet::from_words(words)
    }
}

impl Region for Ellipsoid {
    fn volume(&self) -> u64 {
        let limit = self.x.limit();
        let (wy, wz) = (self.y.weight(&self.x), self.z.weight(&self.x));
        let zs = self.z.all_squares(EXACT_RADIUS);
        let mut volume = 0_u64;
        for (y, layers) in self.y.all_squares(EXACT_RADIUS) {
            let rest = limit - y * wy;
            let layer = zs.clone().fold(0_u64, |sum, (z, rows)| {
                sum.saturating_add(self.x.count(rest - z * wz) * rows)
            });
            volume = volume.saturating_add(layer.saturating_mul(layers));
        }
        volume
    }

    fn outline(&self) -> Vec<Line> {
        let [(x, rx), (y, ry), (z, rz)] = [self.x, self.y, self.z].map(|axis| axis.drawn());
        // Three rings around, at half the height a bit narrower, and four through the poles.
        let around = [-0.5_f64, 0.0, 0.5].map(|height| {
            let width = (1.0 - height * height).sqrt();
            let at = [x, y + ry * height, z];
            (at, [rx * width, 0.0, 0.0], [0.0, 0.0, rz * width])
        });
        let diagonal = std::f64::consts::FRAC_1_SQRT_2;
        let poles = [
            (1.0, 0.0),
            (diagonal, diagonal),
            (0.0, 1.0),
            (-diagonal, diagonal),
        ]
        .map(|(along_x, along_z)| ([x, y, z], [rx * along_x, 0.0, rz * along_z], [0.0, ry, 0.0]));
        around
            .into_iter()
            .chain(poles)
            .flat_map(|(at, u, v)| ring_lines(at, u, v))
            .collect()
    }
}

/// The box an ellipsoid fills; `None` before the first click.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EllipsoidSelection(pub Option<BlockBox>);

impl Select for EllipsoidSelection {
    fn first(&mut self, pos: BlockPos) -> Click {
        put(&mut self.0, Some(BlockBox::new(pos, pos)))
    }

    fn second(&mut self, pos: BlockPos, _max_points: usize) -> Result<Click, SelectionError> {
        let area = self.0.ok_or(SelectionError::MissingCenter)?;
        let grown = grown_to(&area, [pos.x, pos.y, pos.z], [true; 3])?;
        Ok(put(&mut self.0, Some(grown)))
    }

    fn points(&self) -> Vec<BlockPos> {
        self.0.iter().map(middle).collect()
    }

    fn region(&self) -> Result<Arc<dyn Region>, SelectionError> {
        let area = self.0.ok_or(SelectionError::MissingCenter)?;
        Ok(Arc::new(Ellipsoid::inside(&area)))
    }

    fn resize(&mut self, sides: &Sides) -> Result<(), SelectionError> {
        let area = self.0.ok_or(SelectionError::MissingCenter)?;
        if !(0..3).all(|axis| sides.is_even(axis)) {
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
