//! Masks that look at the blocks directly around, also across the borders of sections.

use std::ops::RangeInclusive;

use super::Mask;
use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::common::shared::Failure;
use crate::common::state::Direction;
use crate::op::Reach;
use crate::world::OldWorld;

/// Blocks of which a certain number of neighbours match.
#[derive(Debug)]
pub(super) struct Neighbors {
    mask: Box<dyn Mask>,
    sides: &'static [Direction],
    count: RangeInclusive<u8>,
}

impl Neighbors {
    pub(super) fn new(
        mask: Box<dyn Mask>,
        sides: &'static [Direction],
        count: RangeInclusive<u8>,
    ) -> Self {
        Self { mask, sides, count }
    }

    /// Calls `each` with the blocks of `set` whose neighbour on a side matches, once per side.
    fn for_sides(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        set: &BlockSet,
        mut each: impl FnMut(&BlockSet),
    ) {
        let mut here = BlockSet::EMPTY;
        for &side in self.sides {
            here.unite(&set.stepped(side));
        }
        if !here.is_empty() {
            self.mask.retain(at, old, &mut here);
        }
        for &side in self.sides {
            let back = side.opposite();
            let mut found = here.stepped(back);
            let mut beyond = set.leaving(side);
            if !beyond.is_empty() {
                self.mask.retain(at.offset(side.offset()), old, &mut beyond);
                found.unite(&beyond.leaving(back));
            }
            each(&found);
        }
    }
}

impl Mask for Neighbors {
    fn reach(&self) -> Reach {
        self.mask.reach().moved(1)
    }

    fn failure(&self) -> Option<&Failure> {
        self.mask.failure()
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        if set.is_empty() {
            return;
        }
        if *self.count.start() == 1 && usize::from(*self.count.end()) >= self.sides.len() {
            let mut any = BlockSet::EMPTY;
            self.for_sides(at, old, set, |found| any.unite(found));
            set.intersect(&any);
            return;
        }
        // The number of matching neighbours of each block, as three sets of binary digits.
        let mut digits = [BlockSet::EMPTY; 3];
        self.for_sides(at, old, set, |found| {
            let mut carry = found.clone();
            for digit in &mut digits {
                let mut next = digit.clone();
                next.intersect(&carry);
                digit.toggle(&carry);
                carry = next;
            }
        });
        let mut fitting = BlockSet::EMPTY;
        for count in self.count.clone().take_while(|&count| count < 8) {
            let mut exactly = BlockSet::FULL;
            for (at, digit) in digits.iter().enumerate() {
                if count >> at & 1 == 1 {
                    exactly.intersect(digit);
                } else {
                    exactly.subtract(digit);
                }
            }
            fitting.unite(&exactly);
        }
        set.intersect(&fitting);
    }
}
