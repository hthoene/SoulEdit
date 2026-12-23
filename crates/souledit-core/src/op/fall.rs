//! Shapes whose blocks fall onto the ground.

use std::sync::Arc;

use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateSet;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// Puts a pattern where the blocks of a shape come to rest: each one falls until there is ground
/// or another one of them below it. Blocks that lie in the ground stay there.
#[derive(Debug)]
pub struct FallingFill {
    /// The blocks before they fall.
    pub shape: Arc<dyn Shape>,
    /// The lowest block of the world.
    pub floor: i32,
    /// What stops them.
    pub ground: StateSet,
    /// What they are made of, at the place where they come to rest.
    pub pattern: Box<dyn Pattern>,
    /// That of the context the pattern was read with.
    pub shared: Arc<Shared>,
}

impl FallingFill {
    /// The height at which a block comes to rest, everything up to `support` being taken.
    fn rest(&self, from: BlockPos, support: i32, old: &dyn OldWorld) -> i32 {
        let is_ground = |y| {
            let state = old.state(BlockPos { y, ..from });
            state.is_none_or(|state| self.ground.contains(state))
        };
        let mut y = from.y;
        if !is_ground(y) {
            while y - 1 > support && !is_ground(y - 1) {
                y -= 1;
            }
        }
        y
    }
}

impl ColumnOperation for FallingFill {
    fn bounds(&self) -> BlockBox {
        let area = self.shape.bounds();
        let (min, max) = (area.min(), area.max());
        let y = self.floor.min(min.y);
        BlockBox::new(BlockPos { y, ..min }, max)
    }

    fn reach(&self) -> Reach {
        self.pattern.reach()
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let Some(first) = new.first().map(|section| section.y) else {
            return;
        };
        let mut landed = vec![BlockSet::EMPTY; new.len()];
        // The highest block in each column that is taken, by the places of a layer.
        let mut support = [self.floor.saturating_sub(1); 256];
        for y in self.shape.bounds().section_heights() {
            let section = at.section(y);
            // From the bottom up, so that the lower ones are down before the next one falls.
            for block in self.shape.blocks_in(section).iter() {
                let support = &mut support[block.get() & 255];
                let from = section.block(block);
                *support = self.rest(from, *support, old);
                let to = BlockPos {
                    y: *support,
                    ..from
                };
                let section = usize::try_from((to.y >> 4) - first).ok();
                if let Some(set) = section.and_then(|section| landed.get_mut(section)) {
                    set.insert(to.index());
                }
            }
        }
        for (section, set) in new.iter_mut().zip(&landed) {
            if !set.is_empty() {
                self.pattern.fill(at.section(section.y), old, set, section);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::BlockIndex;
    use crate::common::shape::{Ellipsoid, Shell};
    use crate::common::state::Fact;
    use crate::pattern::Single;
    use crate::sim::{SimClock, SimWorld, states};

    #[test]
    fn blocks_pile_up_on_the_ground_below_them() {
        let table = states();
        let state = |name| table.parse(name).unwrap();
        let wool = state("red_wool");
        // Air with a slope of stone, water on it, and a hole without ground.
        let slope = |x: i32| if x == 1 { -1 } else { 20 + x };
        let mut world = SimWorld::new(0..=4, state("air"), SimClock::default());
        for (x, z) in (-8..8).flat_map(|x| (-8..8).map(move |z| (x, z))) {
            for y in 0..=slope(x) {
                world.set_state(BlockPos::new(x, y, z), state("stone"));
            }
            world.set_state(BlockPos::new(x, slope(x) + 1, z), state("water[level=0]"));
        }
        for (y, hollow) in [(40, false), (40, true), (21, false)] {
            let mut shape: Arc<dyn Shape> =
                Arc::new(Ellipsoid::new(BlockPos::new(0, y, 0), [3.0; 3]));
            if hollow {
                shape = Arc::new(Shell::closed(shape));
            }
            let fill = FallingFill {
                shape: Arc::clone(&shape),
                floor: 0,
                ground: table.with_fact(Fact::Solid).clone(),
                pattern: Box::new(Single(wool)),
                shared: Arc::default(),
            };
            let bounds = fill.bounds();
            for chunk in bounds.chunks() {
                let mut new: Vec<_> = bounds.section_heights().map(SectionContent::keep).collect();
                fill.compute(chunk, &world, &mut new);
                for (x, z) in (0..256).map(|n| (chunk.x * 16 + (n & 15), chunk.z * 16 + (n >> 4))) {
                    let of_shape = (0..80).filter(|&y| {
                        let at = BlockPos::new(x, y, z);
                        shape.blocks_in(at.section()).contains(at.index())
                    });
                    let mut expected: Vec<i32> = of_shape.collect();
                    let ground = slope(x);
                    let mut top = ground;
                    for y in &mut expected {
                        if *y > ground {
                            top += 1;
                            *y = top;
                        }
                    }
                    let heights = bounds.min().y..=bounds.max().y;
                    let found: Vec<i32> = heights
                        .filter(|y| {
                            new[usize::try_from(y >> 4).unwrap()]
                                .blocks
                                .get(BlockIndex::at(x, *y, z))
                                == wool
                        })
                        .collect();
                    assert_eq!(found, expected, "{x} {z} from {y}, hollow: {hollow}");
                }
            }
        }
    }
}
