//! A mask asked at another place.

use super::Mask;
use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::common::shared::Failure;
use crate::op::Reach;
use crate::world::OldWorld;

/// Blocks for which the one at an offset matches.
#[derive(Debug)]
pub(super) struct Moved {
    mask: Box<dyn Mask>,
    offset: [i32; 3],
}

impl Moved {
    pub(super) fn new(mask: Box<dyn Mask>, offset: [i32; 3]) -> Self {
        Self { mask, offset }
    }
}

impl Mask for Moved {
    fn reach(&self) -> Reach {
        let distance = self.offset.map(i32::unsigned_abs);
        self.mask
            .reach()
            .moved(distance.into_iter().max().unwrap_or(0))
    }

    fn failure(&self) -> Option<&Failure> {
        self.mask.failure()
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        let mut found = BlockSet::EMPTY;
        let first = self.offset.map(|d| d >> 4);
        for corner in 0..8 {
            let step: [i32; 3] = std::array::from_fn(|axis| first[axis] + (corner >> axis & 1));
            let inside: [i32; 3] = std::array::from_fn(|axis| self.offset[axis] - step[axis] * 16);
            let mut asked = BlockSet::EMPTY;
            asked.unite_moved(set, inside);
            if asked.is_empty() {
                continue;
            }
            self.mask.retain(at.offset(step), old, &mut asked);
            found.unite_moved(&asked, inside.map(|d| -d));
        }
        set.intersect(&found);
    }
}
