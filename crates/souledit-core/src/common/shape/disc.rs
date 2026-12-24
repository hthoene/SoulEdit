//! Thin discs at any angle.

use super::Shape;
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::BlockSet;

/// A disc one block thick at right angles to a direction.
#[derive(Clone, Copy, Debug)]
pub struct Disc {
    center: BlockPos,
    /// The square of the radius with half a block more.
    square: f64,
    normal: [f64; 3],
    bounds: BlockBox,
}

impl Disc {
    /// Around the block `center`. `normal` may have any length; without one the disc lies flat.
    pub fn new(center: BlockPos, radius: f64, normal: [f64; 3]) -> Self {
        let length = normal.iter().map(|n| n * n).sum::<f64>().sqrt();
        let normal = if length > 1e-9 {
            normal.map(|n| n / length)
        } else {
            [0.0, 1.0, 0.0]
        };
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a cast to a smaller number stops at its limits"
        )]
        let by = (radius + 0.5) as u32;
        Self {
            center,
            square: (radius + 0.5).powi(2),
            normal,
            bounds: BlockBox::new(center, center).grown(by),
        }
    }
}

impl Shape for Disc {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let mut blocks = BlockSet::from_box(section, &self.bounds);
        // The plane goes through one block of each row along the axis it faces most.
        let half = self
            .normal
            .iter()
            .fold(0.0_f64, |most, n| most.max(n.abs()))
            / 2.0;
        let is_inside = |at: BlockPos| {
            let way = [
                at.x - self.center.x,
                at.y - self.center.y,
                at.z - self.center.z,
            ]
            .map(f64::from);
            let height: f64 = way.iter().zip(self.normal).map(|(a, b)| a * b).sum();
            // Of two blocks equally far from the plane only one belongs to it.
            height > -half - 1e-9
                && height <= half - 1e-9
                && way.iter().map(|n| n * n).sum::<f64>() <= self.square
        };
        for block in blocks.clone().iter() {
            if !is_inside(section.block(block)) {
                blocks.remove(block);
            }
        }
        blocks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(disc: &Disc) -> Vec<BlockPos> {
        let bounds = disc.bounds();
        let sections = bounds
            .chunks()
            .flat_map(|chunk| bounds.section_heights().map(move |y| chunk.section(y)));
        let found = sections.flat_map(|at| {
            let set = disc.blocks_in(at);
            set.iter().map(|block| at.block(block)).collect::<Vec<_>>()
        });
        found.collect()
    }

    #[test]
    fn a_disc_is_one_block_thick() {
        let center = BlockPos::new(15, 64, -1);
        let flat = blocks(&Disc::new(center, 3.0, [0.0, -2.0, 0.0]));
        assert!(flat.iter().all(|at| at.y == 64));
        assert_eq!(flat.len(), 37);
        assert_eq!(blocks(&Disc::new(center, 3.0, [0.0; 3])).len(), 37);
        // Seen along the axis it faces most, each column has one block.
        let tilted = blocks(&Disc::new(center, 5.0, [1.0, 2.0, 0.5]));
        let mut columns: Vec<_> = tilted.iter().map(|at| (at.x, at.z)).collect();
        columns.sort_unstable();
        columns.dedup();
        assert_eq!(columns.len(), tilted.len());
        assert!(tilted.contains(&center) && tilted.len() > 50);
    }
}
