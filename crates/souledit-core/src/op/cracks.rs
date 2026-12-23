//! Cracks in a surface: `/brush shatter`.

use std::collections::HashMap;
use std::sync::Arc;

use super::scatter::choose;
use super::{BoxOperation, NewSections, Reach};
use crate::common::noise::gradient;
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::BlockSet;
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::mask::Mask;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// How many blocks the cracks swing to a side.
const SWING: f64 = 1.5;
/// The length of a swing is this part of a block.
const FREQUENCY: f64 = 0.21;
/// How wide they are, as the difference of the ways to the two pieces beside them.
const WIDTH: f64 = 1.4;

/// Puts a pattern along the borders between pieces of a surface.
#[derive(Debug)]
pub struct Cracks {
    /// Where.
    pub shape: Arc<dyn Shape>,
    /// What is the surface.
    pub mask: Box<dyn Mask>,
    /// How many pieces there are.
    pub count: usize,
    /// With what.
    pub pattern: Box<dyn Pattern>,
    /// Decides where the pieces are.
    pub random: PositionRandom,
    /// That of the context the mask and the pattern were read with.
    pub shared: Arc<Shared>,
}

impl BoxOperation for Cracks {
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
        let from = (&*self.shape, &*self.mask, self.random);
        let middles = choose(from, (self.count, 2.0), None, old);
        let middles: Vec<_> = middles.into_iter().map(place).collect();
        let swings = [1, 2, 3].map(|axis| self.random.branch(axis));
        let is_crack = |at: BlockPos| {
            let own = place(at);
            // Half a block off the whole numbers, where the noise is always 0.
            let noisy = own.map(|n| n * FREQUENCY + 0.5);
            let own: [f64; 3] =
                std::array::from_fn(|axis| own[axis] + gradient(swings[axis], noisy) * SWING);
            let (mut nearest, mut next) = (f64::INFINITY, f64::INFINITY);
            for middle in &middles {
                let square: f64 = middle.iter().zip(own).map(|(a, b)| (a - b).powi(2)).sum();
                if square < nearest {
                    (nearest, next) = (square, nearest);
                } else {
                    next = next.min(square);
                }
            }
            next.sqrt() - nearest.sqrt() < WIDTH
        };
        let bounds = self.bounds();
        let heights = bounds.section_heights();
        let mut found: HashMap<SectionPos, BlockSet> = HashMap::new();
        for chunk in bounds.chunks() {
            for at in heights.clone().map(|y| chunk.section(y)) {
                let mut set = self.shape.blocks_in(at);
                if set.is_empty() {
                    continue;
                }
                self.mask.retain(at, old, &mut set);
                let cracks: BlockSet = set.iter().filter(|&b| is_crack(at.block(b))).collect();
                if !cracks.is_empty() {
                    found.insert(at, cracks);
                }
            }
        }
        for (at, set) in found {
            self.pattern.fill(at, old, &set, new.section(at));
        }
    }
}

fn place(at: BlockPos) -> [f64; 3] {
    [at.x, at.y, at.z].map(f64::from)
}
