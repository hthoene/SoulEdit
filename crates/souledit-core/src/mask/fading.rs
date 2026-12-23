//! Blocks by chance, fewer towards the edge of a ball.

use super::Mask;
use crate::common::pos::{BlockPos, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::BlockSet;
use crate::op::Reach;
use crate::world::OldWorld;

/// Takes the block in the middle always and others the more seldom the farther away they are.
#[derive(Clone, Copy, Debug)]
pub struct Fading {
    /// The middle.
    pub center: BlockPos,
    /// The last blocks that have a chance are so far away.
    pub radius: f64,
    /// How fast the chance falls: 0 not at all, 1 evenly, more ever faster.
    pub decay: f64,
    /// The chance in the middle.
    pub most: f64,
    /// Decides about each block.
    pub random: PositionRandom,
}

impl Fading {
    fn takes(&self, at: BlockPos) -> bool {
        let ways = [
            (at.x, self.center.x),
            (at.y, self.center.y),
            (at.z, self.center.z),
        ];
        let square: f64 = ways
            .map(|(a, b)| (f64::from(a) - f64::from(b)).powi(2))
            .iter()
            .sum();
        // One block more, so that those at the radius have a chance.
        let share = 1.0 - square.sqrt() / (self.radius + 1.0);
        #[allow(clippy::cast_precision_loss, reason = "that is precise enough here")]
        let number = (self.random.at(at) >> 32) as f64 / f64::from(u32::MAX);
        share > 0.0 && number <= share.powf(self.decay) * self.most
    }
}

impl Mask for Fading {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn retain(&self, at: SectionPos, _: &dyn OldWorld, set: &mut BlockSet) {
        let taken = set.iter().filter(|&block| self.takes(at.block(block)));
        *set = taken.collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::landscape;

    #[test]
    fn blocks_get_fewer_towards_the_edge() {
        let (world, _) = landscape(1);
        let count = |decay, x: i32| {
            let fading = Fading {
                center: BlockPos::new(8, 8, 8),
                radius: 40.0,
                decay,
                most: 1.0,
                random: PositionRandom::new(5),
            };
            let mut set = BlockSet::FULL;
            fading.retain(SectionPos::new(x, 0, 0), &world, &mut set);
            set.count()
        };
        assert_eq!(count(0.0, 1), 4096);
        let far = [0, 1, 2].map(|x| count(1.0, x));
        assert!(far[0] > far[1] + 500 && far[1] > far[2] + 500, "{far:?}");
        assert!(count(3.0, 1) + 500 < far[1]);
        assert_eq!(count(1.0, 4), 0);
    }
}
