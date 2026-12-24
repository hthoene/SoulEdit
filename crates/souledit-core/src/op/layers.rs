//! Layers that follow the surface: `/brush layer`.

use std::collections::HashMap;
use std::sync::Arc;

use super::dense::Dense;
use super::{BoxOperation, NewSections, Reach};
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::BlockSet;
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::common::state::{Direction, StateId, StateSet};
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// Replaces the blocks of a shape by how deep they lie below the surface.
#[derive(Debug)]
pub struct Layers {
    /// Where.
    pub shape: Arc<dyn Shape>,
    /// What the surface borders on.
    pub air: StateSet,
    /// What the blocks become that touch air, then what those behind them, and so on.
    pub patterns: Vec<Box<dyn Pattern>>,
    /// That of the context the patterns were read with.
    pub shared: Arc<Shared>,
}

impl Layers {
    /// Blocks outside of the shape matter up to this distance.
    fn margin(&self) -> u32 {
        u32::try_from(self.patterns.len()).unwrap_or(u32::MAX)
    }
}

impl BoxOperation for Layers {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn reach(&self) -> Reach {
        let own = Reach::blocks(self.margin());
        self.patterns
            .iter()
            .fold(own, |all, pattern| all.and(pattern.reach()))
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, old: &dyn OldWorld, new: &mut NewSections) {
        let blocks = Dense::read(self.bounds().grown(self.margin()), old);
        let is_solid = |state| state != StateId::KEEP && !self.air.contains(state);
        let (min, max) = (blocks.area.min(), blocks.area.max());
        let mut seen: Vec<bool> = vec![false; blocks.states.len()];
        let beside = |at: BlockPos| {
            let sides = Direction::ALL.map(|side| at.offset(side.offset()));
            sides.into_iter().filter(|&at| blocks.area.contains(at))
        };
        let mut layer = Vec::new();
        for (y, z) in (min.y..=max.y).flat_map(|y| (min.z..=max.z).map(move |z| (y, z))) {
            for at in (min.x..=max.x).map(|x| BlockPos::new(x, y, z)) {
                if is_solid(blocks.at(at)) && beside(at).any(|at| self.air.contains(blocks.at(at)))
                {
                    seen[blocks.place(at)] = true;
                    layer.push(at);
                }
            }
        }
        for pattern in &self.patterns {
            let mut sets: HashMap<SectionPos, BlockSet> = HashMap::new();
            for at in &layer {
                let set = sets.entry(at.section()).or_insert(BlockSet::EMPTY);
                set.insert(at.index());
            }
            for (at, mut set) in sets {
                set.intersect(&self.shape.blocks_in(at));
                if !set.is_empty() {
                    pattern.fill(at, old, &set, new.section(at));
                }
            }
            let mut next = Vec::new();
            for at in layer.into_iter().flat_map(beside) {
                let place = blocks.place(at);
                if !seen[place] && is_solid(blocks.states[place]) {
                    seen[place] = true;
                    next.push(at);
                }
            }
            layer = next;
        }
    }
}
