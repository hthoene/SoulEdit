//! Blots on a surface: `/brush splatter` with seeds.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::moving::copy_block;
use super::scatter::choose;
use super::{BoxOperation, NewSections, Reach};
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::mask::Mask;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// The way to each neighbour, those over the edges and corners too.
const AROUND: [[i32; 3]; 26] = {
    let mut all = [[0; 3]; 26];
    let mut n = 0;
    while n < 26 {
        // The block itself is left out.
        let place = if n < 13 { n } else { n + 1 };
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_possible_wrap,
            reason = "below 27"
        )]
        let place = place as i32;
        all[n] = [place % 3 - 1, place / 9 - 1, place / 3 % 3 - 1];
        n += 1;
    }
    all
};

/// Puts a pattern on blots that grow along a surface from random blocks of it.
#[derive(Debug)]
pub struct Blots {
    /// Where.
    pub shape: Arc<dyn Shape>,
    /// What is the surface.
    pub mask: Box<dyn Mask>,
    /// How many blots there are.
    pub seeds: usize,
    /// How many blocks they reach from their seed at most. With each step a neighbour joins with a
    /// chance of one half, so that the edges are ragged.
    pub steps: u32,
    /// Whether all of a blot gets what the pattern has for its seed.
    pub solid: bool,
    /// With what.
    pub pattern: Box<dyn Pattern>,
    /// Decides where the blots are and how they grow.
    pub random: PositionRandom,
    /// That of the context the mask and the pattern were read with.
    pub shared: Arc<Shared>,
}

impl Blots {
    /// The blocks of each blot, its seed first. None belongs to two.
    fn grow(&self, old: &dyn OldWorld) -> Vec<Vec<BlockPos>> {
        let mut free: HashSet<BlockPos> = HashSet::new();
        let bounds = self.shape.bounds();
        for chunk in bounds.chunks() {
            for at in bounds.section_heights().map(|y| chunk.section(y)) {
                let mut set = self.shape.blocks_in(at);
                if !set.is_empty() {
                    self.mask.retain(at, old, &mut set);
                    free.extend(set.iter().map(|block| at.block(block)));
                }
            }
        }
        let from = (&*self.shape, &*self.mask, self.random);
        let mut blots: Vec<_> = choose(from, (self.seeds, 1.0), None, old)
            .into_iter()
            .map(|seed| vec![seed])
            .collect();
        for seed in blots.iter().flatten() {
            free.remove(seed);
        }
        // Where the last step of each has begun: only from there on it grows.
        let mut edges = vec![0; blots.len()];
        for step in 1..=u64::from(self.steps) {
            let chance = self.random.branch(step);
            for (blot, edge) in blots.iter_mut().zip(&mut edges) {
                let last = std::mem::replace(edge, blot.len());
                for index in last..*edge {
                    let from = blot[index];
                    for around in AROUND.map(|offset| from.offset(offset)) {
                        if chance.at(around) & 1 == 0 && free.remove(&around) {
                            blot.push(around);
                        }
                    }
                }
            }
        }
        blots
    }
}

impl BoxOperation for Blots {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn reach(&self) -> Reach {
        self.mask.reach().and(self.pattern.reach())
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, old: &dyn OldWorld, new: &mut NewSections) {
        let blots = self.grow(old);
        if !self.solid {
            let mut sets: HashMap<SectionPos, BlockSet> = HashMap::new();
            for at in blots.into_iter().flatten() {
                let set = sets.entry(at.section()).or_insert(BlockSet::EMPTY);
                set.insert(at.index());
            }
            for (at, set) in sets {
                self.pattern.fill(at, old, &set, new.section(at));
            }
            return;
        }
        for blot in blots {
            let Some(&seed) = blot.first() else {
                continue;
            };
            let mut only = BlockSet::EMPTY;
            only.insert(seed.index());
            let mut choice = SectionContent::keep(seed.section().y);
            self.pattern.fill(seed.section(), old, &only, &mut choice);
            for at in blot {
                copy_block(
                    (&choice, seed.index()),
                    at.index(),
                    new.section(at.section()),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::BlockIndex;
    use crate::common::shape::Ellipsoid;
    use crate::common::state::StateId;
    use crate::sim::landscape;

    fn placed(seeds: usize, steps: u32, solid: bool, seed: u64) -> Vec<(BlockPos, StateId)> {
        let (world, context) = landscape(3);
        let shape = Ellipsoid::new(BlockPos::new(3, 12, 15), [9.0; 3]);
        let blots = Blots {
            shape: Arc::new(shape),
            mask: crate::mask::parse("#surface", &context).unwrap(),
            seeds,
            steps,
            solid,
            pattern: crate::pattern::parse("red_wool,glass", &context).unwrap(),
            random: PositionRandom::new(seed),
            shared: Arc::default(),
        };
        let wanted = ["red_wool", "glass"].map(|name| context.states.parse(name).unwrap());
        let mut new = NewSections::default();
        blots.compute(&world, &mut new);
        let bounds = BoxOperation::bounds(&blots);
        let mut found = Vec::new();
        for chunk in bounds.chunks() {
            for at in bounds.section_heights().map(|y| chunk.section(y)) {
                let blocks = &new.section(at).blocks;
                let states = BlockIndex::all().map(|block| (at.block(block), blocks.get(block)));
                found.extend(states.filter(|(_, state)| wanted.contains(state)));
            }
        }
        assert!(found.iter().all(|&(at, _)| bounds.contains(at)));
        found
    }

    #[test]
    fn blots_grow_with_the_steps_and_are_decided_by_the_seed() {
        let counts = [0, 1, 4].map(|steps| placed(4, steps, true, 1).len());
        assert_eq!(counts[0], 4);
        assert!(counts[0] < counts[1] && counts[1] < counts[2], "{counts:?}");
        assert_eq!(placed(4, 3, true, 1), placed(4, 3, true, 1));
        assert_ne!(placed(4, 3, true, 1), placed(4, 3, true, 2));
    }

    #[test]
    fn a_solid_blot_has_one_state() {
        let kinds = |solid| {
            let blot = placed(1, 4, solid, 5);
            let first = blot[0].1;
            assert!(blot.len() > 8);
            blot.iter().any(|&(_, state)| state != first)
        };
        assert!(!kinds(true));
        assert!(kinds(false));
    }
}
