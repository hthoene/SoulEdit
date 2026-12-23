//! Blending blocks with those around them.

use std::sync::Arc;

use super::dense::{Counts, Dense};
use super::{BlockOperation, Reach};
use crate::common::pos::{BlockBox, SectionPos};
use crate::common::section::SectionContent;
use crate::common::shape::Shape;
use crate::common::state::{StateId, StateSet};
use crate::world::OldWorld;

/// Every block of a shape becomes the most frequent one among the 26 around it.
#[derive(Debug)]
pub struct Blend {
    /// Which blocks change.
    pub shape: Arc<dyn Shape>,
    /// So much more often than the next one the most frequent one has to come.
    pub lead: u32,
    /// Compares only these with all others, if given: where they are more, a block becomes the
    /// most frequent of them, where the others are more, it becomes the most frequent of those.
    pub air: Option<StateSet>,
}

impl Blend {
    /// What a block becomes.
    fn choose(&self, own: StateId, around: impl Iterator<Item = StateId> + Clone) -> StateId {
        let known = around.filter(|&state| state != StateId::KEEP);
        let Some(air) = &self.air else {
            let most = Counts::of(known).most();
            let leading = most.filter(|&(_, count, second)| count >= second + self.lead);
            return leading.map_or(own, |(state, ..)| state);
        };
        let count = |of_air: bool| {
            let of_kind = known.clone().filter(|&state| air.contains(state) == of_air);
            u32::try_from(of_kind.count()).unwrap_or(0)
        };
        let is_air = air.contains(own);
        if count(!is_air) < count(is_air) + self.lead {
            return own;
        }
        let others = known.filter(|&state| air.contains(state) != is_air);
        Counts::of(others).most().map_or(own, |(state, ..)| state)
    }
}

impl BlockOperation for Blend {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn reach(&self) -> Reach {
        Reach::blocks(1)
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        let set = self.shape.blocks_in(at);
        let Some(area) = at.bounds().intersection(&self.shape.bounds()) else {
            return;
        };
        if set.is_empty() {
            return;
        }
        let blocks = Dense::read(area.grown(1), old);
        // Most sections in the ground and in the air are all the same.
        if blocks.states.iter().all(|state| *state == blocks.states[0]) {
            return;
        }
        let mut around = [0; 26];
        let offsets =
            (-1..=1).flat_map(|y| (-1..=1).flat_map(move |z| (-1..=1).map(move |x| [x, y, z])));
        for (step, offset) in around.iter_mut().zip(offsets.filter(|&o| o != [0; 3])) {
            *step = blocks.step(offset);
        }
        for block in set.iter() {
            let place = blocks.place(at.block(block));
            let own = blocks.states[place];
            let around = around.iter().map(|&step| {
                let place = place.wrapping_add_signed(step);
                blocks.states[place]
            });
            let state = self.choose(own, around);
            if state != own {
                new.blocks.set(block, state);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::BlockPos;
    use crate::common::state::Fact;
    use crate::sim::{SimClock, SimWorld, states};

    /// What a block becomes with these 26 around it.
    fn becomes(own: &str, around: &[(&str, usize)], lead: u32, only_air: bool) -> String {
        let table = states();
        let id = |name: &str| table.parse(name).unwrap();
        // At the corner of eight sections.
        let at = BlockPos::new(16, 16, 0);
        let mut world = SimWorld::new(0..=2, id("air"), SimClock::default());
        let mut names = around.iter().flat_map(|&(name, n)| vec![name; n]);
        for (x, y, z) in (0..27).map(|n| (n % 3 - 1, n / 9 - 1, n / 3 % 3 - 1)) {
            let name = if (x, y, z) == (0, 0, 0) {
                own
            } else {
                names.next().unwrap()
            };
            world.set_state(at.offset([x, y, z]), id(name));
        }
        assert_eq!(names.next(), None);
        let blend = Blend {
            shape: Arc::new(BlockBox::new(at, at)),
            lead,
            air: only_air.then(|| table.with_fact(Fact::Air).clone()),
        };
        let mut new = SectionContent::keep(1);
        blend.compute(at.section(), &world, &mut new);
        let state = match new.blocks.get(at.index()) {
            StateId::KEEP => id(own),
            state => state,
        };
        table.text(state).to_string().replace("minecraft:", "")
    }

    #[test]
    fn the_most_frequent_block_wins_if_it_leads() {
        let around = [("stone", 12), ("sand", 11), ("air", 3)];
        assert_eq!(becomes("dirt", &around, 1, false), "stone");
        assert_eq!(becomes("dirt", &around, 2, false), "dirt");
        let even = [("sand", 13), ("stone", 13)];
        assert_eq!(becomes("dirt", &even, 1, false), "dirt");
        // Of two the lower number.
        assert_eq!(becomes("dirt", &even, 0, false), "stone");
    }

    #[test]
    fn only_air_is_compared_with_the_rest() {
        let around = [("air", 11), ("stone", 7), ("sand", 8)];
        assert_eq!(becomes("air", &around, 1, true), "sand");
        assert_eq!(becomes("air", &around, 5, true), "air");
        assert_eq!(becomes("dirt", &around, 1, true), "dirt");
        let open = [("air", 14), ("stone", 12)];
        assert_eq!(becomes("dirt", &open, 1, true), "air");
    }

    #[test]
    fn what_nobody_knows_does_not_count() {
        let table = states();
        let id = |name: &str| table.parse(name).unwrap();
        let world = SimWorld::new(0..=0, id("stone"), SimClock::default());
        let at = BlockPos::new(3, 0, 3);
        let blend = Blend {
            shape: Arc::new(BlockBox::new(at, at)),
            lead: 1,
            air: None,
        };
        let mut new = SectionContent::keep(0);
        blend.compute(at.section(), &world, &mut new);
        assert_eq!(new.blocks.as_uniform(), Some(StateId::KEEP));
    }
}
