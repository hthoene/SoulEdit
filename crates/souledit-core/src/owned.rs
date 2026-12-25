//! Places that belong to somebody, and what an edit leaves out there.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::common::pos::{BlockBox, SectionPos};
use crate::common::section::BlockSet;
use crate::common::shape::Shape;
use crate::engine::Allowed;

/// Sections along x and z that share a list of the places near them.
const TILE: i32 = 8;
/// A place that touches more of these tiles is looked at everywhere.
const MOST_TILES: i64 = 1_024;

/// Places an edit keeps out of. Which they are is asked once, before the edit.
#[derive(Debug, Default)]
pub struct Owned {
    /// Each with the number of blocks that were left out there. A block in two places counts for the
    /// first one.
    places: Vec<(Arc<dyn Shape>, AtomicU64)>,
    tiles: HashMap<[i32; 2], Vec<usize>>,
    everywhere: Vec<usize>,
}

const fn tile(at: SectionPos) -> [i32; 2] {
    [at.x.div_euclid(TILE), at.z.div_euclid(TILE)]
}

impl Owned {
    /// These places, as far as they matter for an edit within some bounds.
    pub fn new(places: impl IntoIterator<Item = Arc<dyn Shape>>, bounds: &BlockBox) -> Self {
        let mut all = Self::default();
        for place in places {
            let number = all.places.len();
            if let Some(near) = place.bounds().intersection(bounds) {
                let [low, high] = [near.min(), near.max()].map(|at| tile(at.section()));
                let side = |axis: usize| i64::from(high[axis]) - i64::from(low[axis]) + 1;
                if side(0).saturating_mul(side(1)) > MOST_TILES {
                    all.everywhere.push(number);
                } else {
                    for x in low[0]..=high[0] {
                        for z in low[1]..=high[1] {
                            all.tiles.entry([x, z]).or_default().push(number);
                        }
                    }
                }
            }
            all.places.push((place, AtomicU64::new(0)));
        }
        all
    }

    /// How many blocks were left out in each place, in the order they were given.
    pub fn left_out(&self) -> impl Iterator<Item = u64> + '_ {
        self.places.iter().map(|(_, count)| count.load(Relaxed))
    }

    /// The boxes around the places, in the order they were given.
    pub fn bounds(&self) -> Vec<BlockBox> {
        self.places
            .iter()
            .map(|(place, _)| place.bounds())
            .collect()
    }

    /// Takes the blocks of all places out of `set` as [`retain`](Allowed::retain) does, without
    /// counting them.
    pub fn leave(&self, at: SectionPos, set: &mut BlockSet) {
        self.take_out(at, set, false);
    }

    fn take_out(&self, at: SectionPos, set: &mut BlockSet, counts: bool) {
        let near = self.tiles.get(&tile(at)).into_iter().flatten();
        for &number in near.chain(&self.everywhere) {
            let Some((place, count)) = self.places.get(number) else {
                continue;
            };
            if place.bounds().intersection(&at.bounds()).is_none() {
                continue;
            }
            let mut inside = place.blocks_in(at);
            inside.intersect(set);
            if inside.is_empty() {
                continue;
            }
            if counts {
                count.fetch_add(inside.count().into(), Relaxed);
            }
            set.subtract(&inside);
        }
    }
}

impl Allowed for Owned {
    fn retain(&self, at: SectionPos, set: &mut BlockSet) {
        self.take_out(at, set, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::BlockPos;

    #[test]
    fn only_what_nobody_owns_is_left_and_each_place_counts_its_blocks() {
        let area = |min: [i32; 3], max: [i32; 3]| {
            let [min, max] = [min, max].map(|[x, y, z]| BlockPos::new(x, y, z));
            BlockBox::new(min, max)
        };
        let huge = area([-30_000, 60, -30_000], [30_000, 60, 30_000]);
        let places = [
            area([4, 0, 4], [5, 200, 5]),
            area([5, 3, 5], [5, 3, 9]),
            huge,
        ];
        let places = places.map(|place| Arc::new(place) as Arc<dyn Shape>);
        let owned = Owned::new(
            places,
            &area([-20_000, -64, -20_000], [20_000, 100, 20_000]),
        );
        assert_eq!(owned.everywhere, [2]);

        let mut lowest = BlockSet::from_box(SectionPos::new(0, 0, 0), &area([0; 3], [15; 3]));
        owned.retain(SectionPos::new(0, 0, 0), &mut lowest);
        assert_eq!(lowest.count(), 4_096 - 4 * 16 - 4);
        let mut far = BlockSet::from_box(SectionPos::new(500, 3, 0), &huge);
        owned.retain(SectionPos::new(500, 3, 0), &mut far);
        assert!(far.is_empty());
        assert_eq!(owned.left_out().collect::<Vec<_>>(), [64, 4, 256]);
    }
}
