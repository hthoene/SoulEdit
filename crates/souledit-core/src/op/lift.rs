//! Moving the blocks of a shape up or down.

use std::sync::Arc;

use super::{BlockOperation, Reach};
use crate::common::nbt::{Compound, EncodedCompound};
use crate::common::pos::{BlockBox, SectionPos};
use crate::common::section::{BlockEntity, BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::state::StateId;
use crate::world::OldWorld;

/// Every block of a shape becomes the one `by` blocks below it. What is pushed out of the shape is
/// gone; what comes in from outside stays there too, but without its data, so that no container
/// is doubled.
#[derive(Debug)]
pub struct Lift {
    /// Which blocks change.
    pub shape: Arc<dyn Shape>,
    /// How far they go up; below 0 down.
    pub by: i32,
    /// What comes from outside the world.
    pub air: StateId,
}

impl BlockOperation for Lift {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn reach(&self) -> Reach {
        Reach::blocks(self.by.unsigned_abs())
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        let set = self.shape.blocks_in(at);
        // A chunk that is not loaded stays.
        if set.is_empty() || old.section(at).is_none() {
            return;
        }
        for block in set.iter() {
            let from = at.block(block).offset([0, -self.by, 0]);
            new.blocks.set(block, old.state(from).unwrap_or(self.air));
        }
        self.move_data(at, old, &set, new);
    }
}

impl Lift {
    /// Takes the data of block entities along.
    fn move_data(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        set: &BlockSet,
        new: &mut SectionContent,
    ) {
        let bounds = at.bounds();
        let heights = (bounds.min().y - self.by) >> 4..=(bounds.max().y - self.by) >> 4;
        for from in heights.map(|y| SectionPos { y, ..at }) {
            let Some(content) = old.section(from) else {
                continue;
            };
            if content.block_entities.is_empty() {
                continue;
            }
            let inside = self.shape.blocks_in(from);
            for entity in &content.block_entities {
                let to = from.block(entity.block).offset([0, self.by, 0]);
                let goes_here = to.section() == at && set.contains(to.index());
                if goes_here && inside.contains(entity.block) {
                    new.block_entities.push(BlockEntity {
                        block: to.index(),
                        data: entity.data.clone(),
                    });
                }
            }
        }
        // Where the same block takes the place of one with data it would keep that.
        let Some(content) = old.section(at) else {
            return;
        };
        for entity in &content.block_entities {
            let block = entity.block;
            let is_same = new.blocks.get(block) == content.blocks.get(block);
            if set.contains(block)
                && is_same
                && !new.block_entities.iter().any(|e| e.block == block)
                && let Ok(data) = EncodedCompound::new(&Compound::new())
            {
                new.block_entities.push(BlockEntity { block, data });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::nbt::Tag;
    use crate::common::pos::BlockPos;
    use crate::sim::{SimClock, SimWorld, states};
    use crate::world::WorldAccess;

    #[test]
    fn everything_in_the_shape_moves_and_no_container_is_doubled() {
        let table = states();
        let id = |name: &str| table.parse(name).unwrap();
        let at = |y| BlockPos::new(5, y, 5);
        for by in [1, -1] {
            let mut world = SimWorld::new(0..=2, id("air"), SimClock::default());
            let chest = "chest[facing=north,type=single]";
            // The lowest and the highest block lie outside of the shape.
            for (y, name) in (14..=18).zip([chest, chest, "stone", chest, chest]) {
                world.set_state(at(y), id(name));
                if name == chest {
                    let mut data = Compound::new();
                    data.insert("height", Tag::Int(y));
                    let data = EncodedCompound::new(&data).unwrap();
                    let block = at(y).index();
                    world.set_block_entity(at(y), BlockEntity { block, data });
                }
            }
            let shape = BlockBox::new(at(15), at(17));
            let lift = Lift {
                shape: Arc::new(shape),
                by,
                air: id("air"),
            };
            let old = world.clone();
            for y in 0..=1 {
                let section = at(y * 16).section();
                let mut new = [SectionContent::keep(y)];
                lift.compute(section, &old, &mut new[0]);
                world.write(section.chunk(), &new).unwrap();
            }
            for y in 14..=18 {
                let from = if shape.contains(at(y)) { y - by } else { y };
                assert_eq!(world.state(at(y)), old.state(at(from)), "{y}");
            }
            // One of the two inside went out, the other one moved, those outside stay.
            let holds = |y: i32| {
                let section = world.section(at(y).section()).unwrap();
                let mut entities = section.block_entities.iter();
                let found = entities.find(|entity| entity.block == at(y).index())?;
                Some(found.data.clone())
            };
            let first = |y: i32| {
                let mut data = Compound::new();
                data.insert("height", Tag::Int(y));
                EncodedCompound::new(&data).unwrap()
            };
            assert_eq!(holds(14), Some(first(14)));
            assert_eq!(holds(16), Some(first(16 - by)));
            assert_eq!(holds(18), Some(first(18)));
            let entering = holds(if by > 0 { 15 } else { 17 }).unwrap();
            assert_eq!(entering, EncodedCompound::new(&Compound::new()).unwrap());
        }
    }
}
