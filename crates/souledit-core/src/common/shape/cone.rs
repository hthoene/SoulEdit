//! Upright cones.

use super::Shape;
use super::round::{Axis, extremes};
use super::rows::{first_block, span};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, SectionPos};
use crate::common::section::BlockSet;

/// An ellipse on x and z whose radii shrink evenly from layer to layer, so that they would be 0
/// one layer beyond the tip.
#[derive(Clone, Copy, Debug)]
pub struct Cone {
    x: Axis,
    z: Axis,
    /// The heights of the widest layer and of the last one.
    base: i32,
    tip: i32,
    /// So thick is the wall of a hollow one.
    wall: Option<u32>,
}

impl Cone {
    /// On the block `center`, with its last layer at the height `tip`, above or below. A radius
    /// (x, z) covers the blocks of the lowest layer up to that distance; half a block is added.
    pub fn new(center: BlockPos, radii: [f64; 2], tip: i32) -> Self {
        Self {
            x: Axis::around(center.x, radii[0]),
            z: Axis::around(center.z, radii[1]),
            base: center.y,
            tip,
            wall: None,
        }
    }

    /// Only the blocks up to `thickness` steps away from the outside. It is open at its base.
    #[must_use]
    pub const fn hollow(self, thickness: u32) -> Self {
        Self {
            wall: Some(thickness),
            ..self
        }
    }

    fn layers(&self) -> i64 {
        i64::from(self.tip.abs_diff(self.base)) + 1
    }

    /// Which layer lies at a height, counted from the base.
    fn layer(&self, y: i64) -> Option<i64> {
        let from_base = y - i64::from(self.base);
        let layer = if self.tip < self.base {
            -from_base
        } else {
            from_base
        };
        (0..self.layers()).contains(&layer).then_some(layer)
    }

    /// The largest square of a distance in a layer; below 0 beyond the tip. The tiny addition
    /// keeps blocks exactly on the edge, as that of [`Axis::limit`].
    #[allow(clippy::cast_precision_loss, reason = "at most 2^32 layers")]
    fn limit(&self, layer: i64) -> f64 {
        let layers = self.layers();
        if layer >= layers {
            return -1.0;
        }
        let share = (layers - layer) as f64 / layers as f64;
        self.x.limit() * (share * share) * (1.0 + 4.0 * f64::EPSILON)
    }
}

impl Shape for Cone {
    fn bounds(&self) -> BlockBox {
        let (x, z) = (self.x.ends(), self.z.ends());
        BlockBox::new(
            BlockPos::new(x.0, self.base, z.0),
            BlockPos::new(x.1, self.tip, z.1),
        )
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let first = first_block(section);
        let layers: [Option<i64>; 16] =
            std::array::from_fn(|y| self.layer(first[1] + i64::try_from(y).unwrap_or(0)));
        let mut present = layers.iter().flatten();
        let Some(one) = present.next() else {
            return BlockSet::EMPTY;
        };
        let (widest, narrowest) = present.fold((*one, *one), |(low, high), &layer| {
            (low.min(layer), high.max(layer))
        });
        let weight = self.z.weight(&self.x);
        let squares = |by: i64| self.z.squares(first[2] + by, weight);
        let zs = squares(0);
        let xs = self.x.squares(first[0], 1.0);
        let ((near_x, far_x), (near_z, far_z)) = (extremes(&xs), extremes(&zs));
        if near_x + near_z > self.limit(widest) {
            return BlockSet::EMPTY;
        }
        let is_whole = layers.iter().all(Option::is_some);
        if is_whole && self.wall.is_none() && far_x + far_z <= self.limit(narrowest) {
            return BlockSet::FULL;
        }
        let wall = self.wall.map(|thick| {
            let thick = i64::from(thick);
            (thick, squares(thick), squares(-thick))
        });
        let mut set = BlockSet::EMPTY;
        for (y, layer) in (0..).zip(layers) {
            let Some(layer) = layer else { continue };
            let limit = self.limit(layer);
            for z in 0..16_i32 {
                let at = z.unsigned_abs() as usize;
                let Some((low, high)) = self.x.within(limit - zs[at]) else {
                    continue;
                };
                let mut row = span(low - first[0], high - first[0]);
                // The cone is convex: a block has all blocks up to so many steps away in it if it
                // has the furthest one of each direction.
                if let Some((thick, south, north)) = &wall {
                    let beside = self.x.within(limit - south[at].max(north[at]));
                    let beyond = self.x.within(self.limit(layer + thick) - zs[at]);
                    if let (Some(beside), Some(beyond)) = (beside, beyond) {
                        let low = (low + thick).max(beside.0).max(beyond.0);
                        let high = (high - thick).min(beside.1).min(beyond.1);
                        row &= !span(low - first[0], high - first[0]);
                    }
                }
                set.set_row(BlockIndex::at(0, y, z), row);
            }
        }
        set
    }
}
