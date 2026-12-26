//! Generating the blocks of a shape anew: `//regen`.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Arc, OnceLock};
use std::vec::IntoIter;

use super::{Clipboard, ContentBuilder, Missing, Room};
use crate::common::biome::BiomeId;
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::section::{Section, SectionContent};
use crate::common::shape::Shape;
use crate::common::state::StateId;
use crate::op::{
    Generated, Operation, Reach, SearchOperation, SearchStep, Terrain, Trouble, Unsettled,
};
use crate::world::{Entity, OldWorld};

/// After so many steps of the generator the engine gets a turn, for others that wait for a worker.
const STEPS_AT_ONCE: u32 = 20;

/// How often it asks again while others use the generator. Each time it waits a moment, all in all
/// about half a minute.
const TRIES: u32 = 300;

/// Fills a clipboard with the content of a shape as the generator of the world makes it, a square
/// of chunks after the other.
#[derive(Debug)]
pub struct Regenerate {
    /// What to fill. Its bounds are those of the shape.
    pub clipboard: Arc<Clipboard>,
    /// What to generate, inside the world.
    pub shape: Arc<dyn Shape>,
    /// Who generates it.
    pub terrain: Arc<dyn Terrain>,
    /// Another seed than that of the world.
    pub seed: Option<i64>,
    /// The chunks along a side of a square. The squares lie on a fixed grid, so that a chunk comes
    /// out the same whatever else is generated.
    pub side: u32,
    /// Whether biomes come along.
    pub biomes: bool,
    /// The most entities, if they come along.
    pub entities: Option<u64>,
    /// Where the content goes.
    pub room: Room,
    /// The most block entities.
    pub max_block_entities: u64,
    /// What to do with the filled clipboard.
    pub then: Option<Operation>,
    /// Where it notes which blocks of the shape still have to react in the world, if they get there.
    pub unsettled: Option<Arc<Unsettled>>,
    /// Why the generator has given nothing, if so.
    pub trouble: Arc<OnceLock<Trouble>>,
}

/// It on its way.
struct Regenerating {
    order: Regenerate,
    /// The lowest chunk of each square that is still to come.
    squares: Box<dyn Iterator<Item = ChunkPos> + Send + Sync>,
    /// The one that is due once others let it.
    waits: Option<ChunkPos>,
    now: Option<Square>,
    builder: Option<ContentBuilder>,
    sections: Vec<SectionContent>,
    blocks: Section,
    biomes: Section<BiomeId>,
    entities: Vec<Entity>,
    /// Steps of the generator since the engine had its turn.
    steps: u32,
    /// How often others were in the way since it last got on.
    tries: u32,
    /// Chunks of the squares that are over.
    seen: u64,
}

/// Chunks that are generated together.
struct Square {
    generated: Box<dyn Generated>,
    /// Steps done and all steps.
    progress: [u32; 2],
    /// Those with blocks of the shape.
    chunks: IntoIter<ChunkPos>,
    count: u64,
}

/// Why it ends early.
enum Stop {
    Generator(Trouble),
    Clipboard(Missing),
}

impl From<Trouble> for Stop {
    fn from(trouble: Trouble) -> Self {
        Self::Generator(trouble)
    }
}

impl From<Missing> for Stop {
    fn from(missing: Missing) -> Self {
        Self::Clipboard(missing)
    }
}

impl Regenerate {
    /// The edit. If it does not get to its end, the clipboard stays without content.
    pub fn into_operation(self) -> Operation {
        let side = i32::try_from(self.side.max(1)).unwrap_or(1);
        let square = move |at: ChunkPos| {
            let low = |at: i32| at.div_euclid(side).saturating_mul(side);
            ChunkPos::new(low(at.x), low(at.z))
        };
        let bounds = self.shape.bounds();
        let squares: Box<dyn Iterator<Item = _> + Send + Sync> =
            if let Some(chunks) = self.shape.chunks() {
                let squares = chunks.into_iter().map(square).map(|at| (at.x, at.z));
                let squares: BTreeSet<_> = squares.collect();
                Box::new(squares.into_iter().map(|(x, z)| ChunkPos::new(x, z)))
            } else {
                let low = square(bounds.min().section().chunk());
                let high = bounds.max().section().chunk();
                let step = side.unsigned_abs() as usize;
                let along_x = (low.x..=high.x).step_by(step);
                Box::new(along_x.flat_map(move |x| {
                    let along_z = (low.z..=high.z).step_by(step);
                    along_z.map(move |z| ChunkPos::new(x, z))
                }))
            };
        let heights = bounds.section_heights();
        Operation::Search(Box::new(Regenerating {
            squares,
            waits: None,
            now: None,
            builder: None,
            sections: heights.map(SectionContent::keep).collect(),
            blocks: Section::uniform(StateId::KEEP),
            biomes: Section::uniform(BiomeId::KEEP),
            entities: Vec::new(),
            steps: 0,
            tries: 0,
            seen: 0,
            order: self,
        }))
    }

    /// The part of a square in which the shape has blocks.
    fn chunks_in(&self, low: ChunkPos) -> Vec<ChunkPos> {
        let bounds = self.shape.bounds();
        let Some(both) = self.square(low).intersection(&bounds) else {
            return Vec::new();
        };
        let has_blocks = |chunk: &ChunkPos| {
            let mut heights = bounds.section_heights();
            heights.any(|y| !self.shape.blocks_in(chunk.section(y)).is_empty())
        };
        both.chunks().filter(has_blocks).collect()
    }

    /// The box of a square, as high as the shape.
    fn square(&self, low: ChunkPos) -> BlockBox {
        let by = i32::try_from(self.side.max(1) - 1).unwrap_or(0);
        let high = ChunkPos::new(low.x.saturating_add(by), low.z.saturating_add(by));
        let bounds = self.shape.bounds();
        let (min, max) = (bounds.min().section().y, bounds.max().section().y);
        BlockBox::new(
            low.section(min).bounds().min(),
            high.section(max).bounds().max(),
        )
    }
}

impl Regenerating {
    /// Puts the blocks of the shape in a chunk into the clipboard.
    fn keep(&mut self, chunk: ChunkPos) -> Result<(), Stop> {
        let (Some(square), Some(builder)) = (&mut self.now, &mut self.builder) else {
            return Ok(());
        };
        for section in &mut self.sections {
            section.reset(section.y);
            if self.order.biomes {
                section.biomes_mut();
            }
        }
        square.generated.read(chunk, &mut self.sections)?;
        for content in &self.sections {
            let at = chunk.section(content.y);
            let set = self.order.shape.blocks_in(at);
            if set.is_empty() {
                continue;
            }
            self.blocks.fill(StateId::KEEP);
            self.blocks
                .fill_from(&set, &content.blocks, |block| block, Some);
            let data = content.block_entities.iter();
            let data = data.filter(|data| set.contains(data.block)).cloned();
            let biomes = content.biomes.as_ref().map(|biomes| {
                self.biomes.fill(BiomeId::KEEP);
                self.biomes.fill_from(&set, biomes, |block| block, Some);
                &mut self.biomes
            });
            builder.put(at, &mut self.blocks, data.collect(), biomes)?;
            if builder.block_entities() > self.order.max_block_entities {
                return Err(Missing::TooManyBlockEntities.into());
            }
        }
        if let Some(unsettled) = &self.order.unsettled {
            let shape = &self.order.shape;
            let is_inside = |at: &BlockPos| shape.blocks_in(at.section()).contains(at.index());
            let found = square.generated.unsettled(chunk)?;
            unsettled.add(found.into_iter().filter(is_inside));
        }
        if let Some(most) = self.order.entities {
            let is_inside = |entity: &Entity| {
                let block = entity.block();
                let set = self.order.shape.blocks_in(block.section());
                set.contains(block.index())
            };
            let found = square.generated.entities(chunk)?;
            self.entities.extend(found.into_iter().filter(is_inside));
            if self.entities.len() as u64 > most {
                return Err(Missing::TooManyEntities.into());
            }
        }
        Ok(())
    }

    /// Lets the engine take its turn.
    fn pause(&mut self) -> SearchStep {
        self.steps = 0;
        SearchStep::Read(Vec::new())
    }

    fn go_on(&mut self) -> Result<SearchStep, Stop> {
        if self.builder.is_none() {
            let order = &self.order;
            let builder = ContentBuilder::new(&order.clipboard.bounds(), order.room.clone())?;
            self.builder = Some(builder);
        }
        let Some(square) = &mut self.now else {
            let Some(low) = self.waits.take().or_else(|| self.squares.next()) else {
                return self.finish();
            };
            let chunks = self.order.chunks_in(low);
            if !chunks.is_empty() {
                let area = self.order.square(low);
                let generated = match self.order.terrain.generate(area, self.order.seed) {
                    Err(Trouble::Busy) if self.tries < TRIES => {
                        self.tries += 1;
                        self.waits = Some(low);
                        return Ok(self.pause());
                    }
                    generated => generated?,
                };
                self.tries = 0;
                self.now = Some(Square {
                    generated,
                    progress: [0, 1],
                    count: chunks.len() as u64,
                    chunks: chunks.into_iter(),
                });
            }
            return Ok(SearchStep::Again);
        };
        if square.progress[0] < square.progress[1] {
            square.progress = square.generated.go_on()?;
            self.steps += 1;
            return Ok(if self.steps < STEPS_AT_ONCE {
                SearchStep::Again
            } else {
                self.pause()
            });
        }
        if let Some(chunk) = square.chunks.next() {
            self.keep(chunk)?;
            return Ok(SearchStep::Again);
        }
        self.seen += square.count;
        // Before the next one takes memory.
        self.now = None;
        Ok(self.pause())
    }

    fn finish(&mut self) -> Result<SearchStep, Stop> {
        if let Some(builder) = self.builder.take() {
            let entities = std::mem::take(&mut self.entities);
            self.order.clipboard.fill(Ok(builder.finish(entities)?));
        }
        Ok(self
            .order
            .then
            .take()
            .map_or(SearchStep::Done, SearchStep::Go))
    }
}

impl SearchOperation for Regenerating {
    fn bounds(&self) -> BlockBox {
        self.order.shape.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        self.order.shape.chunks()
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn holds_others(&self) -> bool {
        self.order.then.is_some()
    }

    fn seen(&self) -> Option<u64> {
        let part = self.now.as_ref().map_or(0, |square| {
            let [done, all] = square.progress.map(u64::from);
            square.count * done / all.max(1)
        });
        Some(self.seen + part)
    }

    fn step(&mut self, _: &[ChunkPos], _: &dyn OldWorld) -> SearchStep {
        self.go_on().unwrap_or_else(|stop| {
            let missing = match stop {
                Stop::Generator(trouble) => {
                    let _ = self.order.trouble.set(trouble);
                    Missing::Cancelled
                }
                Stop::Clipboard(missing) => missing,
            };
            self.order.clipboard.fill(Err(missing));
            SearchStep::Done
        })
    }
}

impl fmt::Debug for Regenerating {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Regenerating").field(&self.order).finish()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    use super::*;
    use crate::common::shape::Ellipsoid;
    use crate::engine::Memory;
    use crate::sim::{SimClock, SimWorld};

    /// Fills each chunk with a state of its own and notes what it was asked for.
    #[derive(Clone, Debug, Default)]
    struct Fake {
        areas: Arc<Mutex<Vec<BlockBox>>>,
        open: Arc<AtomicU32>,
        asked: Arc<AtomicU32>,
        steps: u32,
        /// From which call on others are in the way, and for how many.
        busy: Option<(usize, usize)>,
    }

    fn state(chunk: ChunkPos) -> StateId {
        let number = (chunk.x + 50) * 100 + chunk.z + 50;
        StateId::new(number.cast_unsigned()).unwrap()
    }

    impl Terrain for Fake {
        fn generate(&self, area: BlockBox, _: Option<i64>) -> Result<Box<dyn Generated>, Trouble> {
            let asked = self.asked.fetch_add(1, Relaxed) as usize;
            if let Some((from, count)) = self.busy
                && (from..from + count).contains(&asked)
            {
                return Err(Trouble::Busy);
            }
            assert_eq!(self.open.fetch_add(1, Relaxed), 0, "one at a time");
            self.areas.lock().unwrap().push(area);
            Ok(Box::new(self.clone()))
        }

        fn feature(&self, _: &str) -> Box<dyn crate::op::Planner> {
            unreachable!()
        }

        fn structure(&self, _: &str, _: ChunkPos) -> Box<dyn crate::op::Planner> {
            unreachable!()
        }
    }

    impl Generated for Fake {
        fn go_on(&mut self) -> Result<[u32; 2], Trouble> {
            self.steps += 1;
            Ok([self.steps, 50])
        }

        fn read(&mut self, chunk: ChunkPos, into: &mut [SectionContent]) -> Result<(), Trouble> {
            assert_eq!(self.steps, 50);
            for section in into {
                section.blocks.fill(state(chunk));
            }
            Ok(())
        }

        fn entities(&self, _: ChunkPos) -> Result<Vec<Entity>, Trouble> {
            Ok(Vec::new())
        }

        fn unsettled(&self, chunk: ChunkPos) -> Result<Vec<BlockPos>, Trouble> {
            let low = chunk.section(4).bounds().min();
            Ok(vec![low.offset([0, 6, 0]), low.offset([0, 15, 0])])
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            if self.steps > 0 {
                self.open.fetch_sub(1, Relaxed);
            }
        }
    }

    fn order(terrain: &Fake) -> Regenerate {
        let shape = Ellipsoid::new(BlockPos::new(10, 70, -10), [40.0, 9.0, 25.0]);
        Regenerate {
            clipboard: Arc::new(Clipboard::new(shape.bounds(), shape.bounds().min())),
            shape: Arc::new(shape),
            terrain: Arc::new(terrain.clone()),
            seed: None,
            side: 3,
            biomes: false,
            entities: None,
            room: Room::of(Arc::new(Memory::new(1 << 30))),
            max_block_entities: 0,
            then: None,
            unsettled: Some(Arc::default()),
            trouble: Arc::default(),
        }
    }

    /// Runs it to its end and answers the greatest progress.
    fn run(order: Regenerate) -> u64 {
        let world = SimWorld::new(-4..=19, StateId::new(0).unwrap(), SimClock::default());
        let Operation::Search(mut search) = order.into_operation() else {
            unreachable!()
        };
        let mut seen = 0;
        loop {
            let step = search.step(&[], &world);
            let now = search.seen().unwrap();
            assert!(now >= seen);
            seen = now;
            match step {
                SearchStep::Again => {}
                SearchStep::Read(chunks) => assert_eq!(chunks.len(), 0),
                SearchStep::Go(_) => unreachable!(),
                SearchStep::Done => return seen,
            }
        }
    }

    #[test]
    fn squares_of_a_fixed_grid_fill_the_shape() {
        // Others are in the way for a while.
        let mut terrain = Fake::default();
        terrain.busy = Some((2, 50));
        let order = order(&terrain);
        let (clipboard, shape) = (Arc::clone(&order.clipboard), Arc::clone(&order.shape));
        let unsettled = order.unsettled.clone().unwrap();
        assert!(run(order) > 0);
        let areas = terrain.areas.lock().unwrap();
        // Chunks -2 to 3 along x and -3 to 0 along z. In one corner of them the shape has no block.
        assert_eq!(areas.len(), 5);
        for area in &*areas {
            let low = area.min().section().chunk();
            assert_eq!((low.x.rem_euclid(3), low.z.rem_euclid(3)), (0, 0));
            assert_eq!(area.size()[0], 48);
        }
        let content = clipboard.content().unwrap();
        assert_eq!(content.blocks(), count(&*shape));
        let set = unsettled.blocks_in(ChunkPos::new(0, -1).section(4));
        assert!(set.contains(BlockPos::new(0, 70, -16).index()));
        // Not in the shape.
        assert_eq!(set.count(), 1);
    }

    fn count(shape: &dyn Shape) -> u64 {
        let bounds = shape.bounds();
        let sections = bounds.chunks().flat_map(|chunk| {
            let heights = bounds.section_heights();
            heights.map(move |y| chunk.section(y))
        });
        sections
            .map(|at| shape.blocks_in(at).iter().count() as u64)
            .sum()
    }

    #[test]
    fn trouble_on_the_way_leaves_nothing() {
        let mut terrain = Fake::default();
        terrain.busy = Some((2, usize::MAX / 2));
        let order = order(&terrain);
        let (clipboard, trouble) = (Arc::clone(&order.clipboard), Arc::clone(&order.trouble));
        run(order);
        assert_eq!(trouble.get(), Some(&Trouble::Busy));
        assert_eq!(clipboard.content().unwrap_err(), Missing::Cancelled);
        assert_eq!(terrain.areas.lock().unwrap().len(), 2);
    }
}
