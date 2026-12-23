//! Wearing terrain away and letting it grow.

use std::sync::Arc;

use super::dense::{Counts, Dense};
use super::{BoxOperation, NewSections, Reach};
use crate::common::pos::BlockBox;
use crate::common::shape::Shape;
use crate::common::state::{Direction, StateId, StateSet};
use crate::world::OldWorld;

/// Passes over the blocks of a shape, first some that wear away, then some that let grow. Each one
/// reads the result of the one before.
#[derive(Debug)]
pub struct Morph {
    /// Which blocks change.
    pub shape: Arc<dyn Shape>,
    /// What counts as terrain.
    pub solid: StateSet,
    /// Terrain with enough other blocks beside it becomes the most frequent of those.
    pub erode: Pass,
    /// Other blocks with enough terrain beside them become the most frequent of that.
    pub dilate: Pass,
}

/// How a kind of pass works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pass {
    /// So many of the six neighbours it takes.
    pub neighbors: u32,
    /// How often.
    pub times: u32,
}

impl BoxOperation for Morph {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn reach(&self) -> Reach {
        Reach::blocks(1)
    }

    fn compute(&self, old: &dyn OldWorld, new: &mut NewSections) {
        let bounds = self.shape.bounds();
        let mut blocks = Dense::read(bounds.grown(1), old);
        let heights = bounds.section_heights();
        let sections = bounds
            .chunks()
            .flat_map(|chunk| heights.clone().map(move |y| chunk.section(y)));
        // Each with its place and its first state.
        let mut changing = Vec::new();
        for at in sections {
            for block in self.shape.blocks_in(at).iter() {
                let place = blocks.place(at.block(block));
                let state = blocks.states[place];
                if state != StateId::KEEP {
                    changing.push((at, block, place, state));
                }
            }
        }
        let sides = Direction::ALL.map(|side| blocks.step(side.offset().map(|n| n as isize)));
        let erode = std::iter::repeat_n((self.erode, true), self.erode.times as usize);
        let dilate = std::iter::repeat_n((self.dilate, false), self.dilate.times as usize);
        let mut found = Vec::new();
        for (pass, of_solid) in erode.chain(dilate) {
            found.clear();
            for &(_, _, place, _) in &changing {
                if self.solid.contains(blocks.states[place]) != of_solid {
                    continue;
                }
                let beside = sides.map(|step| blocks.states[place.wrapping_add_signed(step)]);
                let others = beside.into_iter().filter(|&state| {
                    state != StateId::KEEP && self.solid.contains(state) != of_solid
                });
                let count = others.clone().count();
                if count < pass.neighbors.max(1) as usize {
                    continue;
                }
                if let Some((state, ..)) = Counts::of(others).most() {
                    found.push((place, state));
                }
            }
            for &(place, state) in &found {
                blocks.states[place] = state;
            }
        }
        for (at, block, place, before) in changing {
            if blocks.states[place] != before {
                new.section(at).blocks.set(block, blocks.states[place]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::common::pos::BlockPos;
    use crate::common::shape::Ellipsoid;
    use crate::common::state::Fact;
    use crate::common::testing::Rng;
    use crate::sim::{SimClock, SimWorld, states};

    #[test]
    fn passes_are_those_of_a_slow_version() {
        let table = states();
        let names = ["air", "air", "water[level=0]", "stone", "sand", "dirt"];
        let ids = names.map(|name| table.parse(name).unwrap());
        let solid = table.with_fact(Fact::Solid);
        for (seed, passes) in [(1, [2, 1, 5, 1]), (2, [5, 1, 2, 1]), (3, [3, 2, 3, 3])] {
            let mut rng = Rng::new(seed);
            // It ends above the world.
            let center = BlockPos::new(15, 28, -1);
            let shape = Ellipsoid::new(center, [5.0; 3]);
            let mut world = SimWorld::new(0..=1, ids[0], SimClock::default());
            let around = BlockBox::new(center, center).grown(7);
            let all = |area: BlockBox| {
                let (min, max) = (area.min(), area.max());
                (min.x..=max.x).flat_map(move |x| {
                    (min.y..=max.y)
                        .flat_map(move |y| (min.z..=max.z).map(move |z| BlockPos::new(x, y, z)))
                })
            };
            let mut blocks = HashMap::new();
            for at in all(around).filter(|at| at.y < 32) {
                let state = ids[rng.below(6) as usize];
                world.set_state(at, state);
                blocks.insert(at, state);
            }
            let [min_erode, erode, min_dilate, dilate] = passes;
            let pass = |neighbors, times| Pass { neighbors, times };
            let morph = Morph {
                shape: Arc::new(shape),
                solid: solid.clone(),
                erode: pass(min_erode, erode),
                dilate: pass(min_dilate, dilate),
            };
            let mut new = NewSections::default();
            morph.compute(&world, &mut new);

            let before = blocks.clone();
            let is_inside = |at: BlockPos| shape.blocks_in(at.section()).contains(at.index());
            let steps = (0..erode + dilate).map(|step| {
                if step < erode {
                    (min_erode, true)
                } else {
                    (min_dilate, false)
                }
            });
            for (least, of_solid) in steps {
                let last = blocks.clone();
                for (&at, state) in blocks.iter_mut().filter(|(at, _)| is_inside(**at)) {
                    if solid.contains(*state) != of_solid {
                        continue;
                    }
                    let beside: Vec<_> = Direction::ALL
                        .iter()
                        .filter_map(|side| last.get(&at.offset(side.offset())))
                        .filter(|state| solid.contains(**state) != of_solid)
                        .collect();
                    if beside.len() >= least as usize {
                        let mut kinds: Vec<_> = beside.iter().map(|state| state.get()).collect();
                        kinds.sort_unstable();
                        kinds.dedup();
                        let mut best = (0, *state);
                        for kind in kinds {
                            let kind = StateId::new(kind.into()).unwrap();
                            let found = beside.iter().filter(|s| ***s == kind).count();
                            if found > best.0 {
                                best = (found, kind);
                            }
                        }
                        *state = best.1;
                    }
                }
            }
            let mut changed = 0;
            for (at, state) in blocks {
                let found = match new.section(at.section()).blocks.get(at.index()) {
                    StateId::KEEP => before[&at],
                    found => found,
                };
                assert_eq!(found, state, "seed {seed}, {at:?}");
                changed += u32::from(found != before[&at]);
            }
            assert!(changed > 50, "seed {seed}: {changed}");
        }
    }
}
