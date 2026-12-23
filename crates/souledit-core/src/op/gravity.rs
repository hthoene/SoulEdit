//! Letting the blocks of a region fall.

use std::sync::Arc;

use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::section::{BlockEntity, BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateSet;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// Every block of a shape drops in its column until it lies on another one, in their order.
/// Blocks outside of the shape stay and carry what falls on them.
#[derive(Debug)]
pub struct Gravity {
    /// Which blocks fall.
    pub shape: Arc<dyn Shape>,
    /// The lowest height at which one comes to rest.
    pub floor: i32,
    /// What does not count as a block.
    pub air: StateSet,
    /// What takes the places left empty.
    pub left: Box<dyn Pattern>,
    /// That of the context the pattern was read with.
    pub shared: Arc<Shared>,
}

impl ColumnOperation for Gravity {
    fn bounds(&self) -> BlockBox {
        let area = self.shape.bounds();
        let (min, max) = (area.min(), area.max());
        let y = self.floor.min(min.y);
        BlockBox::new(BlockPos { y, ..min }, max)
    }

    fn reach(&self) -> Reach {
        self.left.reach()
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, chunk: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let Some(first) = new.first().map(|section| section.y) else {
            return;
        };
        let place = |y: i32| usize::try_from((y >> 4) - first).unwrap_or(usize::MAX);
        let (mut left, mut taken) = (vec![BlockSet::EMPTY; new.len()], Vec::new());
        taken.clone_from(&left);
        // Where the next block of each column comes to rest, by the places of a layer.
        let mut rest = [self.floor; 256];
        for number in 0..new.len() {
            let at = chunk.section(new[number].y);
            let Some(content) = old.section(at) else {
                return;
            };
            let falling = self.shape.blocks_in(at);
            let mut blocks = BlockSet::from_box(at, &self.bounds());
            blocks.subtract(&content.blocks.matching(&self.air));
            // From the bottom up.
            for block in blocks.iter() {
                let from = at.block(block);
                let rest = &mut rest[block.get() & 255];
                if !falling.contains(block) || *rest >= from.y {
                    *rest = from.y + 1;
                    continue;
                }
                let to = BlockPos { y: *rest, ..from };
                *rest += 1;
                let Some(section) = new.get_mut(place(to.y)) else {
                    continue;
                };
                section.blocks.set(to.index(), content.blocks.get(block));
                taken[place(to.y)].insert(to.index());
                left[number].insert(block);
                if content.block_entities.is_empty() {
                    continue;
                }
                let mut entities = content.block_entities.iter();
                if let Some(entity) = entities.find(|entity| entity.block == block) {
                    section.block_entities.push(BlockEntity {
                        block: to.index(),
                        data: entity.data.clone(),
                    });
                }
            }
        }
        for ((section, mut left), taken) in new.iter_mut().zip(left).zip(&taken) {
            left.subtract(taken);
            if !left.is_empty() {
                self.left
                    .fill(chunk.section(section.y), old, &left, section);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::nbt::{Compound, EncodedCompound};
    use crate::common::shape::Ellipsoid;
    use crate::common::state::Fact;
    use crate::common::testing::Rng;
    use crate::pattern::Single;
    use crate::sim::{SimClock, SimWorld, states};
    use crate::world::WorldAccess;

    #[test]
    fn blocks_drop_onto_the_next_one_in_their_order() {
        let table = states();
        let id = |name: &str| table.parse(name).unwrap();
        let chest = id("chest[facing=north,type=single]");
        let kinds = [id("stone"), id("sand"), chest];
        for (seed, floor) in [(1, 0), (2, 17), (3, 5)] {
            let mut rng = Rng::new(seed);
            let mut world = SimWorld::new(0..=3, id("air"), SimClock::default());
            for at in (0..64 * 256).map(|n| BlockPos::new(n % 16, n >> 8, n >> 4 & 15)) {
                if rng.below(4) == 0 {
                    let state = kinds[rng.below(3) as usize];
                    world.set_state(at, state);
                    if state == chest {
                        let data = EncodedCompound::new(&Compound::new()).unwrap();
                        let block = at.index();
                        world.set_block_entity(at, BlockEntity { block, data });
                    }
                }
            }
            let shape = Ellipsoid::new(BlockPos::new(8, 30, 8), [9.0, 13.0, 9.0]);
            let gravity = Gravity {
                shape: Arc::new(shape),
                floor,
                air: table.with_fact(Fact::Air).clone(),
                left: Box::new(Single(id("water[level=0]"))),
                shared: Arc::default(),
            };
            let old = world.clone();
            let chunk = ChunkPos::new(0, 0);
            let heights = gravity.bounds().section_heights();
            let mut new: Vec<_> = heights.map(SectionContent::keep).collect();
            gravity.compute(chunk, &old, &mut new);
            world.write(chunk, &new).unwrap();
            for (x, z) in (0..256).map(|n| (n & 15, n >> 4)) {
                let state = |world: &SimWorld, y| world.state(BlockPos::new(x, y, z)).unwrap();
                let mut expected: Vec<_> = (0..64).map(|y| state(&old, y)).collect();
                let falls = |y: i32| {
                    let at = BlockPos::new(x, y, z);
                    shape.blocks_in(at.section()).contains(at.index())
                };
                let mut lefts = Vec::new();
                let floor = usize::try_from(floor).unwrap();
                for mut to in floor + 1..64 {
                    if expected[to] == id("air") || !falls(i32::try_from(to).unwrap()) {
                        continue;
                    }
                    lefts.push(to);
                    while to > floor && expected[to - 1] == id("air") {
                        expected.swap(to, to - 1);
                        to -= 1;
                    }
                }
                for y in lefts {
                    if expected[y] == id("air") {
                        expected[y] = id("water[level=0]");
                    }
                }
                let found: Vec<_> = (0..64).map(|y| state(&world, y)).collect();
                assert_eq!(found, expected, "seed {seed}, {x} {z}");
            }
            for y in 0..4 {
                let section = world.section(chunk.section(y)).unwrap();
                let chests = section.blocks.blocks_of(chest);
                let data: BlockSet = section.block_entities.iter().map(|e| e.block).collect();
                assert_eq!(data, chests, "seed {seed}");
            }
        }
    }
}
