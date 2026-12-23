//! Pyramids with a square base.

use super::Shape;
use super::rows::{first_block, span};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, SectionPos};
use crate::common::section::BlockSet;

/// Square layers, each two blocks narrower than the one below, up to a single block.
#[derive(Clone, Copy, Debug)]
pub struct Pyramid {
    /// The middle of the lowest layer.
    center: BlockPos,
    layers: u32,
}

impl Pyramid {
    /// On the block `center`, with at least one layer.
    pub fn new(center: BlockPos, layers: u32) -> Self {
        Self {
            center,
            layers: layers.max(1),
        }
    }
}

impl Shape for Pyramid {
    fn bounds(&self) -> BlockBox {
        let by = i32::try_from(self.layers - 1).unwrap_or(i32::MAX);
        BlockBox::new(
            self.center.offset([-by, 0, -by]),
            self.center.offset([by, by, by]),
        )
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let [x, y, z] = first_block(section);
        let [middle_x, base, middle_z] =
            [self.center.x, self.center.y, self.center.z].map(i64::from);
        let mut set = BlockSet::EMPTY;
        for layer in 0..16 {
            let height = y + i64::from(layer) - base;
            // So many blocks the layer reaches to each side.
            let by = i64::from(self.layers) - 1 - height;
            if height < 0 || by < 0 {
                continue;
            }
            let row = span(middle_x - by - x, middle_x + by - x);
            let rows = span(middle_z - by - z, middle_z + by - z);
            for z in (0..16).filter(|z| rows >> z & 1 == 1) {
                set.set_row(BlockIndex::at(0, layer, z), row);
            }
        }
        set
    }
}
