//! Single blocks at random places, some distance apart.

use std::collections::HashMap;
use std::sync::Arc;

use super::{BoxOperation, NewSections, Reach};
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::BlockSet;
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateSet;
use crate::mask::Mask;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// Puts a pattern on some of the blocks of a shape that match a mask, or on top of them.
#[derive(Debug)]
pub struct Scatter {
    /// Where.
    pub shape: Arc<dyn Shape>,
    /// Which blocks can be chosen.
    pub mask: Box<dyn Mask>,
    /// How many are chosen.
    pub points: usize,
    /// So far they are apart at least.
    pub distance: f64,
    /// If given, the block above gets the pattern, and only blocks with one of these above can be
    /// chosen.
    pub on_top: Option<StateSet>,
    /// What to put there.
    pub pattern: Box<dyn Pattern>,
    /// Decides which ones are chosen.
    pub random: PositionRandom,
    /// That of the context the mask and the pattern were read with.
    pub shared: Arc<Shared>,
}

/// Up to so many blocks of a shape that match a mask, chosen at random and at least so far apart.
/// With `on_top` the blocks above them, where one of these states is.
pub(crate) fn choose(
    (shape, mask, random): (&dyn Shape, &dyn Mask, PositionRandom),
    (points, distance): (usize, f64),
    on_top: Option<&StateSet>,
    old: &dyn OldWorld,
) -> Vec<BlockPos> {
    let bounds = shape.bounds();
    let heights = bounds.section_heights();
    let sections = bounds
        .chunks()
        .flat_map(|chunk| heights.clone().map(move |y| chunk.section(y)));
    // By a random number of each place, so the order of the work does not matter.
    let mut places = Vec::new();
    for at in sections {
        let mut set = shape.blocks_in(at);
        if set.is_empty() {
            continue;
        }
        mask.retain(at, old, &mut set);
        for block in set.iter() {
            let mut place = at.block(block);
            let number = random.at(place);
            if let Some(free) = on_top {
                place.y += 1;
                if !old.state(place).is_some_and(|state| free.contains(state)) {
                    continue;
                }
            }
            places.push((number, place));
        }
    }
    places.sort_unstable_by_key(|&(number, at)| (number, at.x, at.y, at.z));
    let square = distance * distance;
    let is_apart = |a: BlockPos, b: BlockPos| {
        let ways = [a.x - b.x, a.y - b.y, a.z - b.z].map(f64::from);
        ways.map(|way| way * way).iter().sum::<f64>() >= square
    };
    let mut chosen: Vec<BlockPos> = Vec::new();
    for (_, place) in places {
        if chosen.len() >= points {
            break;
        }
        if chosen.iter().all(|&other| is_apart(place, other)) {
            chosen.push(place);
        }
    }
    chosen
}

impl BoxOperation for Scatter {
    fn bounds(&self) -> BlockBox {
        let area = self.shape.bounds();
        let above = i32::from(self.on_top.is_some());
        BlockBox::new(area.min(), area.max().offset([0, above, 0]))
    }

    fn reach(&self) -> Reach {
        self.mask.reach().and(self.pattern.reach())
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, old: &dyn OldWorld, new: &mut NewSections) {
        let mut sets: HashMap<SectionPos, BlockSet> = HashMap::new();
        let from = (&*self.shape, &*self.mask, self.random);
        let on_top = self.on_top.as_ref();
        for place in choose(from, (self.points, self.distance), on_top, old) {
            let set = sets.entry(place.section()).or_insert(BlockSet::EMPTY);
            set.insert(place.index());
        }
        for (at, set) in sets {
            self.pattern.fill(at, old, &set, new.section(at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::BlockIndex;
    use crate::common::shape::Ellipsoid;
    use crate::common::state::Fact;
    use crate::pattern::Single;
    use crate::sim::landscape;

    fn placed(points: usize, distance: f64, on_top: bool, seed: u64) -> Vec<BlockPos> {
        let (world, context) = landscape(3);
        let table = &context.states;
        let wool = table.parse("red_wool").unwrap();
        let shape = Ellipsoid::new(BlockPos::new(3, 12, 15), [9.0; 3]);
        let scatter = Scatter {
            shape: Arc::new(shape),
            mask: crate::mask::parse("#surface", &context).unwrap(),
            points,
            distance,
            on_top: on_top.then(|| table.with_fact(Fact::Air).clone()),
            pattern: Box::new(Single(wool)),
            random: PositionRandom::new(seed),
            shared: Arc::default(),
        };
        let mut new = NewSections::default();
        scatter.compute(&world, &mut new);
        let bounds = BoxOperation::bounds(&scatter);
        let mut found = Vec::new();
        for chunk in bounds.chunks() {
            for y in bounds.section_heights() {
                let at = chunk.section(y);
                let is_put = |&block: &BlockIndex| new.section(at).blocks.get(block) == wool;
                let blocks: Vec<_> = BlockIndex::all().filter(is_put).collect();
                found.extend(blocks.into_iter().map(|block| at.block(block)));
            }
        }
        for &at in &found {
            assert!(bounds.contains(at));
            let is_air = table
                .with_fact(Fact::Air)
                .contains(world.state(at).unwrap());
            assert_eq!(is_air, on_top, "{at:?}");
        }
        found
    }

    #[test]
    fn places_are_chosen_by_the_seed_and_keep_their_distance() {
        let some = placed(8, 4.0, false, 1);
        assert_eq!(some.len(), 8);
        for (number, a) in some.iter().enumerate() {
            for b in &some[..number] {
                let ways = [a.x - b.x, a.y - b.y, a.z - b.z];
                let square: i32 = ways.iter().map(|way| way * way).sum();
                assert!(square >= 16, "{a:?} {b:?}");
            }
        }
        assert_eq!(some, placed(8, 4.0, false, 1));
        assert_ne!(some, placed(8, 4.0, false, 2));
        assert_eq!(placed(5, 1.0, true, 3).len(), 5);
        // When there is no room for more, there are fewer.
        assert!(placed(1000, 9.0, false, 4).len() < 40);
    }
}
