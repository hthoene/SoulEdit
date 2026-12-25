//! Shapes in a box that get narrower towards its top: pyramids, hipped roofs and cones.

use super::{Cylinder, Shape};
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::BlockSet;

/// The largest one in a box. Its lowest layer fills the box, and the highest one is as narrow as
/// can be: over a square a point, over a longer base a ridge.
#[derive(Clone, Copy, Debug)]
pub struct Tapered {
    area: BlockBox,
    is_round: bool,
}

impl Tapered {
    /// With corners.
    pub const fn pyramid(area: BlockBox) -> Self {
        let is_round = false;
        Self { area, is_round }
    }

    /// Without corners.
    pub const fn cone(area: BlockBox) -> Self {
        let is_round = true;
        Self { area, is_round }
    }

    /// The box around the layer at a height of the box.
    fn layer(&self, y: i32) -> BlockBox {
        let (min, max) = (self.area.min(), self.area.max());
        let steps = i64::from(max.y) - i64::from(min.y);
        let narrow = (i64::from(max.x) - i64::from(min.x)).min(i64::from(max.z) - i64::from(min.z));
        let most = narrow / 2;
        let up = i64::from(y) - i64::from(min.y);
        // Rounded to the nearest block.
        let aside = if steps == 0 {
            0
        } else {
            (2 * up * most + steps) / (2 * steps)
        };
        let aside = i32::try_from(aside).unwrap_or(0);
        BlockBox::new(
            BlockPos::new(min.x + aside, y, min.z + aside),
            BlockPos::new(max.x - aside, y, max.z - aside),
        )
    }
}

impl Shape for Tapered {
    fn bounds(&self) -> BlockBox {
        self.area
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let Some(part) = section.bounds().intersection(&self.area) else {
            return BlockSet::EMPTY;
        };
        let mut all = BlockSet::EMPTY;
        for y in part.min().y..=part.max().y {
            let layer = self.layer(y);
            all.unite(&if self.is_round {
                Cylinder::inside(&layer).blocks_in(section)
            } else {
                BlockSet::from_box(section, &layer)
            });
        }
        all
    }
}
