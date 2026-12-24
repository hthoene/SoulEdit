//! Balls and boulders with dents.

use super::Shape;
use crate::common::noise::gradient;
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::BlockSet;

/// A ball with random dents, which may also be more like a cube.
#[derive(Clone, Copy, Debug)]
pub struct Rock {
    /// The middle.
    pub center: BlockPos,
    /// No block is farther away along an axis.
    pub radius: f64,
    /// 1 is a ball, 0 a cube.
    pub roundness: f64,
    /// So many dents lie side by side on the way from the middle to the outside.
    pub frequency: f64,
    /// The deepest dents reach so far to the middle, from 0 to 1.
    pub amplitude: f64,
    /// Decides where the dents are.
    pub random: PositionRandom,
}

impl Rock {
    fn is_inside(&self, at: BlockPos) -> bool {
        let edge = self.radius + 0.5;
        let way = [
            at.x - self.center.x,
            at.y - self.center.y,
            at.z - self.center.z,
        ]
        .map(|n| f64::from(n) / edge);
        let ball = way.iter().map(|n| n * n).sum::<f64>().sqrt();
        let cube = way.iter().fold(0.0_f64, |most, n| most.max(n.abs()));
        let away = cube + (ball - cube) * self.roundness;
        if away > 1.0 || away <= 1.0 - self.amplitude {
            return away <= 1.0;
        }
        // Away from the whole numbers, where the noise is always 0.
        let place = way.map(|n| n * self.frequency + 0.5);
        let dent = f64::midpoint(gradient(self.random, place).clamp(-1.0, 1.0), 1.0);
        away <= 1.0 - self.amplitude * dent
    }
}

impl Shape for Rock {
    fn bounds(&self) -> BlockBox {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a cast to a smaller number stops at its limits"
        )]
        let by = (self.radius + 0.5) as u32;
        BlockBox::new(self.center, self.center).grown(by)
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let area = BlockSet::from_box(section, &self.bounds());
        let inside = area.iter().filter(|&at| self.is_inside(section.block(at)));
        inside.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::shape::Ellipsoid;

    #[test]
    fn a_rock_is_a_ball_with_dents_or_corners() {
        let center = BlockPos::new(3, 20, -30);
        let rock = |roundness, amplitude| Rock {
            center,
            radius: 6.0,
            roundness,
            frequency: 1.5,
            amplitude,
            random: PositionRandom::new(7),
        };
        let blocks = |shape: &dyn Shape| {
            let bounds = shape.bounds();
            let sections = bounds
                .chunks()
                .flat_map(|chunk| bounds.section_heights().map(move |y| chunk.section(y)));
            sections.map(|at| shape.blocks_in(at)).collect::<Vec<_>>()
        };
        let count = |sets: &[BlockSet]| sets.iter().map(BlockSet::count).sum::<u32>();
        let ball = blocks(&Ellipsoid::new(center, [6.0; 3]));
        assert_eq!(blocks(&rock(1.0, 0.0)), ball);
        assert_eq!(count(&blocks(&rock(0.0, 0.0))), 13 * 13 * 13);
        let dented = blocks(&rock(1.0, 0.5));
        assert!(dented.iter().zip(&ball).all(|(dented, ball)| {
            let mut outside = dented.clone();
            outside.subtract(ball);
            outside.is_empty()
        }));
        let (some, all) = (count(&dented), count(&ball));
        assert!(all / 4 < some && some < all * 9 / 10, "{some} of {all}");
    }
}
