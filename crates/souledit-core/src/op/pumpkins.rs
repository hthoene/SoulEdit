//! Pumpkin patches: `/pumpkins`.

use std::sync::Arc;

use super::surface::{chance, highest};
use super::{Placed, PlacementOperation, Reach};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::random::PositionRandom;
use crate::common::shape::Shape;
use crate::common::state::{StateId, StateSet};
use crate::world::OldWorld;

/// A patch reaches so far from its middle.
const PATCH: i32 = 3;
/// How much higher or lower than its middle the ground in a patch may be.
const SLOPE: i32 = 2;
/// Of 100 places at the middle of a patch so many get leaves; fewer further out.
const LEAVES: u64 = 75;
/// Of 100 places in a patch so many get a pumpkin.
const PUMPKINS: u64 = 18;

/// Puts patches of pumpkins among leaves on some columns of a shape.
#[derive(Debug)]
pub struct Pumpkins {
    /// Where patches may start.
    pub shape: Arc<dyn Shape>,
    /// How many of 100 columns with the right ground get a patch.
    pub density: f64,
    /// What a patch can start on.
    pub ground: StateSet,
    /// What the rest of it can lie on.
    pub firm: StateSet,
    /// What gives way.
    pub free: StateSet,
    /// The pumpkins; one of them is chosen for each place.
    pub pumpkins: Vec<StateId>,
    /// What lies around them.
    pub leaves: StateId,
    /// Decides about everything.
    pub random: PositionRandom,
}

impl Pumpkins {
    fn is_free(&self, old: &dyn OldWorld, at: BlockPos) -> bool {
        old.state(at).is_some_and(|state| self.free.contains(state))
    }

    /// The place above the ground near a height in the column of `at`.
    fn on_ground(&self, old: &dyn OldWorld, at: BlockPos) -> Option<BlockPos> {
        let mut places = (-SLOPE..=SLOPE).rev().map(|by| at.offset([0, by, 0]));
        places.find(|&place| {
            let below = old.state(place.offset([0, -1, 0]));
            below.is_some_and(|state| self.firm.contains(state)) && self.is_free(old, place)
        })
    }

    /// Puts a patch around the block above its ground.
    fn patch(&self, middle: BlockPos, old: &dyn OldWorld, out: &mut Placed) {
        let random = self.random.branch(self.random.at(middle));
        for (x, z) in (-PATCH..=PATCH).flat_map(|x| (-PATCH..=PATCH).map(move |z| (x, z))) {
            let away = u64::from((x * x + z * z).unsigned_abs());
            if away > 9 {
                continue;
            }
            let number = random.at(BlockPos::new(x, 0, z));
            let throw = (number >> 32) % 100;
            let Some(place) = self.on_ground(old, middle.offset([x, 0, z])) else {
                continue;
            };
            if away == 0 || throw < PUMPKINS {
                let count = self.pumpkins.len().max(1) as u64;
                let which = usize::try_from((number & 0xffff_ffff) % count).ok();
                if let Some(&pumpkin) = which.and_then(|which| self.pumpkins.get(which)) {
                    out.put(place, pumpkin);
                }
            } else if throw < PUMPKINS + LEAVES.saturating_sub(away * 7) {
                out.put_loosely(place, self.leaves);
            }
        }
    }
}

impl PlacementOperation for Pumpkins {
    /// The ground of the patches.
    type Things = std::vec::IntoIter<BlockPos>;

    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn spread(&self) -> u32 {
        // Along y one more: a patch lies on its ground.
        PATCH.unsigned_abs().max(SLOPE.unsigned_abs() + 1)
    }

    fn reach(&self) -> Reach {
        Reach::blocks(self.spread())
    }

    fn find(&self, at: ChunkPos, old: &dyn OldWorld) -> Self::Things {
        let tops = highest(&*self.shape, at, old, |content, found| {
            content.blocks.retain_matching(found, &self.ground);
        });
        let chance = chance(self.density);
        let is_chosen = |top: &BlockPos| self.random.at(BlockPos { y: 0, ..*top }) >> 32 < chance;
        let chosen: Vec<_> = tops.into_iter().flatten().filter(is_chosen).collect();
        chosen.into_iter()
    }

    fn place(&self, things: &mut Self::Things, old: &dyn OldWorld, out: &mut Placed) -> bool {
        let Some(top) = things.next() else {
            return false;
        };
        let middle = top.offset([0, 1, 0]);
        if self.is_free(old, middle) {
            self.patch(middle, old, out);
        }
        true
    }
}
