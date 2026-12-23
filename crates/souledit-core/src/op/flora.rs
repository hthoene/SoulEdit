//! Plants on the ground: `//flora`.

use std::sync::Arc;

use super::surface::{chance, highest};
use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::random::PositionRandom;
use crate::common::section::SectionContent;
use crate::common::shape::Shape;
use crate::common::state::{Direction, StateId, StateSet};
use crate::world::OldWorld;

/// Puts a plant that fits the ground on the highest block of a shape in some of the columns, if
/// there is air.
#[derive(Debug)]
pub struct Flora {
    /// Where to look for the highest block. The plant may come to stand right above it.
    pub shape: Arc<dyn Shape>,
    /// What does not count as a block and gives way.
    pub air: StateSet,
    /// How many of 100 columns get a plant, if there is ground for one.
    pub density: f64,
    /// The kinds of ground. The first one that fits counts.
    pub beds: Vec<Bed>,
    /// Plants that only stand where all four sides are free, such as a cactus.
    pub lonely: StateSet,
    /// What takes a side from them.
    pub blocking: StateSet,
    /// Decides about places and plants.
    pub random: PositionRandom,
}

/// A kind of ground and what grows there.
#[derive(Debug)]
pub struct Bed {
    /// The ground.
    pub ground: StateSet,
    /// The plants, each with how often it comes in relation to the others.
    pub plants: Vec<(StateId, u32)>,
}

const BESIDE: [Direction; 4] = [
    Direction::North,
    Direction::South,
    Direction::West,
    Direction::East,
];

impl Flora {
    /// The plant for a place above some ground.
    fn choose(
        &self,
        place: BlockPos,
        ground: StateId,
        number: u64,
        old: &dyn OldWorld,
    ) -> Option<StateId> {
        let bed = self.beds.iter().find(|bed| bed.ground.contains(ground))?;
        let total: u64 = bed.plants.iter().map(|&(_, share)| u64::from(share)).sum();
        let mut left = number % total.max(1);
        let chosen = bed.plants.iter().find(|&&(_, share)| {
            let is_chosen = left < u64::from(share);
            left = left.saturating_sub(share.into());
            is_chosen
        });
        let (plant, _) = *chosen?;
        if !self.lonely.contains(plant) || self.is_free_around(place, old) {
            return Some(plant);
        }
        let mut others = bed.plants.iter().map(|&(plant, _)| plant);
        others.find(|&plant| !self.lonely.contains(plant))
    }

    /// Whether a lonely plant can stand there. Places beside each other never both can, so that no
    /// two of the same edit get into each other's way.
    fn is_free_around(&self, place: BlockPos, old: &dyn OldWorld) -> bool {
        (place.x ^ place.z) & 1 == 0
            && BESIDE.iter().all(|side| {
                let state = old.state(place.offset(side.offset()));
                state.is_some_and(|state| !self.blocking.contains(state))
            })
    }
}

impl ColumnOperation for Flora {
    fn bounds(&self) -> BlockBox {
        let area = self.shape.bounds();
        BlockBox::new(area.min(), area.max().offset([0, 1, 0]))
    }

    fn reach(&self) -> Reach {
        Reach::blocks(1)
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let Some(first) = new.first().map(|section| section.y) else {
            return;
        };
        let chance = chance(self.density);
        let plants = self.random.branch(1);
        let tops = highest(&*self.shape, at, old, |content, found| {
            found.subtract(&content.blocks.matching(&self.air));
        });
        for top in tops.into_iter().flatten() {
            if self.random.at(BlockPos { y: 0, ..top }) >> 32 >= chance {
                continue;
            }
            let place = top.offset([0, 1, 0]);
            let is_air = old
                .state(place)
                .is_some_and(|state| self.air.contains(state));
            let Some(ground) = old.state(top).filter(|_| is_air) else {
                continue;
            };
            let section = usize::try_from((place.y >> 4) - first).ok();
            if let Some(plant) = self.choose(place, ground, plants.at(place), old)
                && let Some(section) = section.and_then(|section| new.get_mut(section))
            {
                section.blocks.set(place.index(), plant);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::state::Fact;
    use crate::sim::{SimClock, SimWorld, states};

    #[test]
    fn plants_fit_their_ground_and_cactuses_have_room() {
        let table = states();
        let id = |name: &str| table.parse(name).unwrap();
        let mut world = SimWorld::new(0..=2, id("air"), SimClock::default());
        for (x, z) in (0..32).flat_map(|x| (0..32).map(move |z| (x, z))) {
            let name = match x {
                0..16 => "grass_block",
                16..30 => "sand",
                _ => "stone",
            };
            world.set_state(BlockPos::new(x, 15, z), id(name));
        }
        world.set_state(BlockPos::new(20, 16, 20), id("stone"));
        let [grass, poppy, cactus, bush] = ["short_grass", "poppy", "cactus", "dead_bush"].map(id);
        let only = |state: &str| [id(state)].into_iter().collect::<StateSet>();
        let flora = |density| Flora {
            shape: Arc::new(BlockBox::new(
                BlockPos::new(0, 10, 0),
                BlockPos::new(31, 15, 31),
            )),
            air: table.with_fact(Fact::Air).clone(),
            density,
            beds: vec![
                Bed {
                    ground: only("grass_block"),
                    plants: vec![(grass, 3), (poppy, 1)],
                },
                Bed {
                    ground: only("sand"),
                    plants: vec![(cactus, 1), (bush, 2)],
                },
            ],
            lonely: only("cactus"),
            blocking: table.with_fact(Fact::Solid).clone(),
            random: PositionRandom::new(5),
        };
        for (density, share) in [(100.0, 99..=100), (20.0, 15..=25), (0.0, 0..=0)] {
            let flora = flora(density);
            let mut plants = std::collections::HashMap::new();
            for chunk in flora.bounds().chunks() {
                let mut new = [SectionContent::keep(0), SectionContent::keep(1)];
                flora.compute(chunk, &world, &mut new);
                for block in chunk.section(1).bounds().chunks().flat_map(|_| 0..256) {
                    let at = crate::common::pos::BlockIndex::new(block).unwrap();
                    let state = new[1].blocks.get(at);
                    if state != StateId::KEEP {
                        plants.insert(chunk.section(1).block(at), state);
                    }
                }
            }
            assert!(share.contains(&(plants.len() * 100 / (30 * 32))));
            let count = |state| plants.values().filter(|&&other| other == state).count();
            for (&at, &state) in &plants {
                assert_eq!(at.x < 16, state == grass || state == poppy, "{at:?}");
                assert!(at.x < 30);
                if state == cactus {
                    let mut around = BESIDE.iter().map(|side| at.offset(side.offset()));
                    assert!(around.all(|at| plants.get(&at) != Some(&cactus)
                        && world.state(at).is_some_and(|s| s != id("stone"))));
                }
            }
            if density > 0.0 {
                assert!(count(grass) > count(poppy) && count(poppy) > 0);
                assert!(count(bush) > count(cactus) && count(cactus) > 0);
            }
        }
    }
}
