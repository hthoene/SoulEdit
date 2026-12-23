//! Looking at all blocks of a shape without changing any: `//count`, `//distr` and `//trim`.

use std::fmt::{self, Debug};
use std::ops::RangeInclusive;
use std::sync::Arc;

use super::{CHUNKS_AT_ONCE, Operation, Reach, SearchOperation, SearchStep, Walk, is_sparse};
use crate::common::light::SectionLight;
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, Section, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateId;
use crate::mask::Mask;
use crate::world::OldWorld;

/// As many sections as a step looks at, so that it takes a few milliseconds.
pub(crate) const SECTIONS_AT_ONCE: usize = 512;

/// What a survey wants to know. It sees each section at most once.
pub trait Look: Debug + Send + Sync + 'static {
    /// Whether it is through sooner if it sees the outer chunks first.
    const FROM_OUTSIDE: bool = false;

    /// Whether blocks in this box can still change what it knows.
    fn needs(&self, _area: &BlockBox) -> bool {
        true
    }

    /// Takes in the blocks of a section that count, at least one.
    fn take(&mut self, at: SectionPos, matching: &BlockSet, blocks: &Section);
}

/// Shows a [`Look`] all blocks of a shape that match a mask. [`then`](Self::then) makes an
/// operation of it. Chunks that are not there count as air.
#[derive(Debug)]
pub struct Survey<L> {
    /// Where to look.
    pub shape: Arc<dyn Shape>,
    /// Which blocks count; all without one.
    pub mask: Option<Box<dyn Mask>>,
    /// The state of air.
    pub air: StateId,
    /// Who looks.
    pub look: L,
    /// That of the context the mask was read with.
    pub shared: Arc<Shared>,
}

/// A survey on its way.
struct Surveying<L> {
    shape: Arc<dyn Shape>,
    mask: Option<Box<dyn Mask>>,
    /// A section of air.
    air: SectionContent,
    /// Gone when it is over.
    look: Option<L>,
    shared: Arc<Shared>,
    /// The chunks still to be read.
    chunks: Box<dyn Iterator<Item = ChunkPos> + Send + Sync>,
    chunks_at_once: usize,
    walk: Walk,
    /// Blocks of the shape so far, also those that do not match.
    blocks: u64,
    then: Option<Then<L>>,
}

type Then<L> = Box<dyn FnOnce(L, u64) + Send + Sync>;

impl<L: Look> Survey<L> {
    /// The operation. `then` gets the look and the number of blocks in the shape, in the
    /// background and only if the survey comes to its end.
    pub fn then(self, then: impl FnOnce(L, u64) + Send + Sync + 'static) -> Operation {
        let bounds = self.shape.bounds();
        let chunks: Box<dyn Iterator<Item = _> + Send + Sync> = match self.shape.chunks() {
            Some(chunks) => Box::new(chunks.into_iter()),
            None if L::FROM_OUTSIDE => Box::new(from_outside(&bounds)),
            None => Box::new(bounds.chunks()),
        };
        let heights = bounds.section_heights().count().max(1);
        let mut air = SectionContent::keep(bounds.min().section().y);
        air.blocks.fill(self.air);
        Operation::Search(Box::new(Surveying {
            shape: self.shape,
            mask: self.mask,
            air,
            look: Some(self.look),
            shared: self.shared,
            chunks,
            chunks_at_once: (SECTIONS_AT_ONCE / heights).clamp(1, CHUNKS_AT_ONCE),
            walk: Walk::default(),
            blocks: 0,
            then: Some(Box::new(then)),
        }))
    }
}

impl<L: Look> SearchOperation for Surveying<L> {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let chunks = self.shape.chunks()?;
        is_sparse(&self.shape.bounds(), chunks.len()).then_some(chunks)
    }

    fn reach(&self) -> Reach {
        let mask = self.mask.as_ref();
        mask.map_or(Reach::NONE, |mask| mask.reach())
    }

    fn holds_others(&self) -> bool {
        false
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn step(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        let Some(look) = &mut self.look else {
            return SearchStep::Done;
        };
        let bounds = self.shape.bounds();
        let heights = bounds.section_heights();
        if let Some(at) = self.walk.next(chunks, &heights) {
            let world = OrAir {
                old,
                heights,
                air: &self.air,
            };
            let mut set = self.shape.blocks_in(at);
            self.blocks += u64::from(set.count());
            let is_needed = at.bounds().intersection(&bounds);
            if !is_needed.is_some_and(|part| look.needs(&part)) || set.is_empty() {
                return SearchStep::Again;
            }
            if let Some(mask) = &self.mask {
                mask.retain(at, &world, &mut set);
            }
            if let Some(content) = world.section(at).filter(|_| !set.is_empty()) {
                look.take(at, &set, &content.blocks);
            }
            return SearchStep::Again;
        }
        // What was seen after a formula has failed does not count.
        if self.shared.failure().is_some() {
            return SearchStep::Done;
        }
        if look.needs(&bounds) {
            let (bottom, top) = (*heights.start(), *heights.end());
            let is_needed = |chunk: &ChunkPos| {
                let column = [bottom, top].map(|y| chunk.section(y).bounds());
                let part = column[0].union(&column[1]).intersection(&bounds);
                part.is_some_and(|part| look.needs(&part))
            };
            let next = self.chunks.by_ref().filter(is_needed);
            let next: Vec<_> = next.take(self.chunks_at_once).collect();
            if !next.is_empty() {
                return SearchStep::Read(next);
            }
        }
        if let (Some(look), Some(then)) = (self.look.take(), self.then.take()) {
            then(look, self.blocks);
        }
        SearchStep::Done
    }
}

impl<L: Debug> Debug for Surveying<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Surveying")
            .field("shape", &self.shape)
            .field("mask", &self.mask)
            .field("look", &self.look)
            .finish_non_exhaustive()
    }
}

/// The world with air in the chunks that are not there.
struct OrAir<'a> {
    old: &'a dyn OldWorld,
    /// Those of the survey, which all lie inside the world.
    heights: RangeInclusive<i32>,
    air: &'a SectionContent,
}

impl OldWorld for OrAir<'_> {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        let air = || self.heights.contains(&at.y).then_some(self.air);
        self.old.section(at).or_else(air)
    }

    fn light(&self, at: SectionPos) -> Option<&SectionLight> {
        self.old.light(at)
    }
}

/// The chunks a box touches, one ring after another, the outermost first.
fn from_outside(area: &BlockBox) -> impl Iterator<Item = ChunkPos> + use<> {
    let [low, high] = [area.min(), area.max()].map(|corner| corner.section().chunk());
    let last = (high.x - low.x).min(high.z - low.z) / 2;
    (0..=last).flat_map(move |ring| {
        let (west, east) = (low.x + ring, high.x - ring);
        let (north, south) = (low.z + ring, high.z - ring);
        let rows = [north, south]
            .into_iter()
            .take(1 + usize::from(north < south));
        let columns = [west, east].into_iter().take(1 + usize::from(west < east));
        let rows = rows.flat_map(move |z| (west..=east).map(move |x| ChunkPos::new(x, z)));
        rows.chain(columns.flat_map(move |x| (north + 1..south).map(move |z| ChunkPos::new(x, z))))
    })
}

/// How many blocks match.
#[derive(Debug, Default)]
pub struct Count(pub u64);

impl Look for Count {
    fn take(&mut self, _: SectionPos, matching: &BlockSet, _: &Section) {
        self.0 += u64::from(matching.count());
    }
}

/// How many blocks have which state.
#[derive(Debug, Default)]
pub struct StateCounts {
    /// By the numbers of the states, up to the highest one seen.
    counts: Vec<u64>,
    /// A buffer: the blocks for each palette entry of a section.
    entries: Vec<u32>,
}

impl StateCounts {
    /// The states that were seen and the numbers of their blocks.
    pub fn iter(&self) -> impl Iterator<Item = (StateId, u64)> + '_ {
        let counts = (0..).zip(&self.counts).filter(|&(_, &count)| count > 0);
        counts.filter_map(|(id, &count)| Some((StateId::new(id)?, count)))
    }
}

impl Look for StateCounts {
    fn take(&mut self, _: SectionPos, matching: &BlockSet, blocks: &Section) {
        let palette = blocks.palette();
        self.entries.clear();
        self.entries.resize(palette.len(), 0);
        match blocks.indices().filter(|_| palette.len() > 1) {
            None => self.entries[0] = matching.count(),
            Some(indices) if matching.is_full() => {
                for &entry in indices {
                    self.entries[usize::from(entry)] += 1;
                }
            }
            Some(indices) => {
                for block in matching.iter() {
                    self.entries[usize::from(indices[block.get()])] += 1;
                }
            }
        }
        for (state, &count) in palette.iter().zip(&self.entries) {
            if count == 0 {
                continue;
            }
            let place = usize::from(state.get());
            if self.counts.len() <= place {
                self.counts.resize(place + 1, 0);
            }
            self.counts[place] += u64::from(count);
        }
    }
}

/// The smallest box around all blocks that match, `None` without any.
#[derive(Debug, Default)]
pub struct Extent(pub Option<BlockBox>);

impl Look for Extent {
    /// Chunks inside the box that is known already need no look.
    const FROM_OUTSIDE: bool = true;

    fn needs(&self, area: &BlockBox) -> bool {
        self.0.is_none_or(|known| known.union(area) != known)
    }

    fn take(&mut self, at: SectionPos, matching: &BlockSet, _: &Section) {
        let found = matching.extent(at);
        self.0 = match (self.0, found) {
            (Some(known), Some(found)) => Some(known.union(&found)),
            (known, found) => known.or(found),
        };
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashSet};
    use std::sync::Mutex;

    use super::*;
    use crate::common::pos::BlockPos;
    use crate::common::shape::Ellipsoid;
    use crate::common::testing::Rng;
    use crate::mask;
    use crate::sim::landscape;

    fn area(min: [i32; 3], max: [i32; 3]) -> BlockBox {
        let [a, b] = [min, max].map(|[x, y, z]| BlockPos::new(x, y, z));
        BlockBox::new(a, b)
    }

    /// What a look knows in the end, the blocks in the shape and the chunks it has asked for.
    fn survey<L: Look>(survey: Survey<L>, world: &dyn OldWorld) -> (L, u64, Vec<ChunkPos>) {
        let result = Arc::new(Mutex::new(None));
        let slot = Arc::clone(&result);
        let operation = survey.then(move |look, blocks| {
            *slot.lock().unwrap() = Some((look, blocks));
        });
        let Operation::Search(mut search) = operation else {
            panic!("no search");
        };
        let (mut chunks, mut asked) = (Vec::new(), Vec::new());
        while let SearchStep::Read(next) = search.whole_step(&chunks, world) {
            asked.extend(&next);
            chunks = next;
        }
        let (look, blocks) = result.lock().unwrap().take().unwrap();
        (look, blocks, asked)
    }

    fn with<L>(
        look: L,
        shape: &Arc<dyn Shape>,
        mask: Option<Box<dyn Mask>>,
        air: StateId,
    ) -> Survey<L> {
        Survey {
            shape: Arc::clone(shape),
            mask,
            air,
            look,
            shared: Arc::default(),
        }
    }

    #[test]
    fn surveys_equal_going_block_by_block() {
        let (world, context) = landscape(5);
        let shapes: [Arc<dyn Shape>; 3] = [
            Arc::new(area([-37, 3, -20], [40, 45, 33])),
            Arc::new(area([3, 20, 3], [3, 30, 60])),
            Arc::new(Ellipsoid::new(BlockPos::new(3, 24, 5), [30.5, 20.5, 40.5])),
        ];
        let air = context.states.parse("air").unwrap();
        for shape in shapes {
            // Nothing is both stone and dirt.
            for text in ["", "#existing", "stone", ">stone", "stone dirt"] {
                let mask = || (!text.is_empty()).then(|| mask::parse(text, &context).unwrap());
                let matching = mask();
                let (mut all, mut counts, mut extent) = (0, BTreeMap::new(), Extent(None));
                for at in shape.bounds().chunks().flat_map(|chunk| {
                    let heights = shape.bounds().section_heights();
                    heights.map(move |y| chunk.section(y))
                }) {
                    let set = shape.blocks_in(at);
                    for block in set.iter() {
                        all += 1;
                        let mut one: BlockSet = [block].into_iter().collect();
                        if let Some(mask) = &matching {
                            mask.retain(at, &world, &mut one);
                        }
                        if one.is_empty() {
                            continue;
                        }
                        let at = at.block(block);
                        *counts.entry(world.state(at).unwrap()).or_insert(0) += 1;
                        let one = BlockBox::new(at, at);
                        extent.0 = Some(extent.0.map_or(one, |known| known.union(&one)));
                    }
                }
                let (found, blocks, _) = survey(with(Count(0), &shape, mask(), air), &world);
                assert_eq!((found.0, blocks), (counts.values().sum(), all), "{text}");
                let states = with(StateCounts::default(), &shape, mask(), air);
                let (found, blocks, _) = survey(states, &world);
                assert_eq!(found.iter().collect::<BTreeMap<_, _>>(), counts, "{text}");
                assert_eq!(blocks, all);
                let (found, ..) = survey(with(Extent(None), &shape, mask(), air), &world);
                assert_eq!(found.0, extent.0, "{text}");
            }
        }
    }

    #[test]
    fn rings_cover_each_chunk_once_from_the_outside() {
        let mut random = Rng::new(3);
        for _ in 0..50 {
            let mut size = || i32::try_from(random.below(130)).unwrap();
            let area = area([-20, 0, 9], [size() - 20, 0, size() + 9]);
            let rings: Vec<_> = from_outside(&area).collect();
            let all: HashSet<_> = area.chunks().collect();
            assert_eq!(rings.len(), all.len(), "{area:?}");
            assert_eq!(rings.into_iter().collect::<HashSet<_>>(), all);
        }
    }

    #[test]
    fn an_extent_leaves_out_what_cannot_change_it() {
        let (world, context) = landscape(5);
        let shape: Arc<dyn Shape> = Arc::new(area([0, 0, 0], [799, 15, 799]));
        let air = context.states.parse("air").unwrap();
        let everything = with(Extent(None), &shape, None, air);
        let (found, _, asked) = survey(everything, &world);
        assert_eq!(found.0, Some(shape.bounds()));
        // The outer ring has 196 of the 2,500 chunks.
        assert!(asked.len() < 300, "{}", asked.len());
    }
}
