//! Features and structures of the game, planned before they come into the world.

use std::collections::HashMap;
use std::fmt;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use super::surface::{chance, highest};
use super::terrain::{MOST_COPIED, Planned, Planner, Trouble, Unsettled};
use super::{
    BlockOperation, CHUNKS_AT_ONCE, EntityOperation, Operation, Reach, SearchOperation, SearchStep,
};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockEntity, SectionContent};
use crate::common::shape::Shape;
use crate::common::slant::Pose;
use crate::common::state::{StateId, StateSet};
use crate::engine::RecordError;
use crate::entity::Way;
use crate::world::{Entity, OldWorld};

/// How often it looks again for a chunk that has gone before it was copied.
const TRIES: u32 = 3;

/// Plans things at some places on a copy of the world and puts what came of them into the world.
/// [`into_operation`](Self::into_operation) makes an operation of it.
#[derive(Debug)]
pub struct Planning {
    /// Who plans them.
    pub planner: Box<dyn Planner>,
    /// Where they start.
    pub places: Places,
    /// So many chunks around those with places a thing may reach.
    pub around: u32,
    /// The lowest and the highest block of the world.
    pub heights: RangeInclusive<i32>,
    /// The most block entities and entities all of them may have.
    pub most: [u64; 2],
    /// Decides about places and shapes.
    pub random: PositionRandom,
}

/// Where things start.
#[derive(Debug)]
pub enum Places {
    /// At a block.
    At(BlockPos),
    /// On the ground of some columns of a shape.
    Ground {
        /// Where the ground is looked for.
        shape: Arc<dyn Shape>,
        /// How many of 100 columns get one.
        density: f64,
        /// What is ground, and what must not be above it.
        ground: StateSet,
    },
}

/// What came of it, for whoever tells about it.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Why there is nothing.
    pub trouble: OnceLock<Trouble>,
    /// How many had room.
    pub placed: AtomicU64,
    /// Which blocks still have to react once they are in the world.
    pub unsettled: Arc<Unsettled>,
    entities: OnceLock<Vec<Entity>>,
}

/// The way there.
struct Search {
    order: Planning,
    bounds: BlockBox,
    outcome: Arc<Outcome>,
    /// What it copies, once it is known.
    area: Option<BlockBox>,
    /// The chunks still to be read, the next one last.
    to_read: Vec<ChunkPos>,
    tries: u32,
    is_copied: bool,
    /// Where things are still to be planned, the next one last.
    places: Vec<BlockPos>,
    has_places: bool,
    sections: HashMap<SectionPos, SectionContent>,
    entities: Vec<Entity>,
}

/// Puts blocks into the world that are known.
#[derive(Debug)]
struct Put {
    sections: HashMap<SectionPos, SectionContent>,
    bounds: BlockBox,
}

/// The entities that belong to them.
#[derive(Debug)]
struct Spawn {
    outcome: Arc<Outcome>,
    /// The new ids are made of it.
    seed: u64,
}

impl Places {
    fn bounds(&self) -> BlockBox {
        match self {
            Self::At(at) => BlockBox::new(*at, *at),
            Self::Ground { shape, .. } => shape.bounds(),
        }
    }
}

impl Planning {
    /// What it does to blocks and to entities, and where the outcome will be.
    pub fn into_operation(self) -> (Operation, Box<dyn EntityOperation>, Arc<Outcome>) {
        let outcome = Arc::<Outcome>::default();
        let places = self.places.bounds();
        let by = i32::try_from(self.around.saturating_mul(16)).unwrap_or(i32::MAX);
        let low = places.min().offset([-by, 0, -by]).section().bounds().min();
        let high = places.max().offset([by, 0, by]).section().bounds().max();
        let bounds = BlockBox::new(
            BlockPos::new(low.x, *self.heights.start(), low.z),
            BlockPos::new(high.x, *self.heights.end(), high.z),
        );
        let spawn = Spawn {
            outcome: Arc::clone(&outcome),
            seed: self.random.branch(2).at(places.min()),
        };
        let search = Search {
            bounds,
            outcome: Arc::clone(&outcome),
            area: None,
            to_read: Vec::new(),
            tries: 0,
            is_copied: false,
            places: Vec::new(),
            has_places: false,
            sections: HashMap::new(),
            entities: Vec::new(),
            order: self,
        };
        (
            Operation::Search(Box::new(search)),
            Box::new(spawn),
            outcome,
        )
    }
}

impl Search {
    /// Notes the places in chunks that were read.
    fn find(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) {
        let Places::Ground {
            shape,
            density,
            ground,
        } = &self.order.places
        else {
            return;
        };
        let (chance, random) = (chance(*density), self.order.random);
        for &chunk in chunks {
            let tops = highest(&**shape, chunk, old, |content, found| {
                content.blocks.retain_matching(found, ground);
            });
            let starts = tops.into_iter().flatten().filter(|top| {
                let above = old.state(top.offset([0, 1, 0]));
                random.at(BlockPos { y: 0, ..*top }) >> 32 < chance
                    && above.is_some_and(|above| !ground.contains(above))
            });
            self.places.extend(starts.map(|top| top.offset([0, 1, 0])));
        }
    }

    /// The next chunks to read, or none.
    fn next_chunks(&mut self) -> Option<SearchStep> {
        let rest = self.to_read.len().saturating_sub(CHUNKS_AT_ONCE);
        let next = self.to_read.split_off(rest);
        (!next.is_empty()).then_some(SearchStep::Read(next))
    }

    fn go_on(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> Result<SearchStep, Trouble> {
        let Some(area) = self.area else {
            let laid_out = self.order.planner.lay_out()?;
            let area = laid_out.unwrap_or(self.bounds);
            let is_inside = self
                .bounds
                .intersection(&BlockBox::new(
                    BlockPos {
                        y: self.bounds.min().y,
                        ..area.min()
                    },
                    BlockPos {
                        y: self.bounds.min().y,
                        ..area.max()
                    },
                ))
                .is_some_and(|both| {
                    let flat = |at: BlockPos| [at.x, at.z];
                    flat(both.min()) == flat(area.min()) && flat(both.max()) == flat(area.max())
                });
            if !is_inside || area.chunks().take(MOST_COPIED + 1).count() > MOST_COPIED {
                return Err(Trouble::TooLarge);
            }
            self.area = Some(area);
            self.to_read = area.chunks().collect();
            return Ok(self.next_chunks().unwrap_or(SearchStep::Done));
        };
        if !self.is_copied {
            if !self.has_places {
                self.find(chunks, old);
            }
            if let Some(next) = self.next_chunks() {
                return Ok(next);
            }
            if !self.has_places {
                self.has_places = true;
                if let Places::At(at) = self.order.places {
                    self.places.push(at);
                }
                if self.places.is_empty() {
                    return Ok(SearchStep::Done);
                }
            }
            match self.order.planner.copy(area) {
                Ok(is_copied) => self.is_copied = is_copied,
                // They were there a moment ago.
                Err(Trouble::NotLoaded) if self.tries < TRIES => {
                    self.tries += 1;
                    self.to_read = area.chunks().collect();
                }
                Err(trouble) => return Err(trouble),
            }
            return Ok(self.next_chunks().unwrap_or(SearchStep::Again));
        }
        let Some(at) = self.places.pop() else {
            let sections = &self.sections;
            let is_ours = |at: &BlockPos| {
                let section = sections.get(&at.section());
                section.is_some_and(|section| section.blocks.get(at.index()) != StateId::KEEP)
            };
            let unsettled = self.order.planner.unsettled()?;
            self.outcome
                .unsettled
                .add(unsettled.into_iter().filter(is_ours));
            return Ok(self.finish());
        };
        let planned = self
            .order
            .planner
            .plan(at, self.order.random.branch(1).at(at))?;
        self.take(planned)?;
        Ok(SearchStep::Again)
    }

    /// Lays a thing over those before it.
    fn take(&mut self, planned: Planned) -> Result<(), Trouble> {
        let Planned {
            blocks,
            block_entities,
            entities,
        } = planned;
        if !blocks.is_empty() || !entities.is_empty() {
            self.outcome.placed.fetch_add(1, Relaxed);
        }
        for (at, state) in blocks {
            let section = self
                .sections
                .entry(at.section())
                .or_insert_with(|| SectionContent::keep(at.y >> 4));
            section.blocks.set(at.index(), state);
            section
                .block_entities
                .retain(|data| data.block != at.index());
        }
        for (at, data) in block_entities {
            // Only blocks it has set have data.
            let block = at.index();
            if let Some(section) = self.sections.get_mut(&at.section())
                && section.blocks.get(block) != StateId::KEEP
            {
                section.block_entities.retain(|data| data.block != block);
                section.block_entities.push(BlockEntity { block, data });
            }
        }
        self.entities.extend(entities);
        let [most_block_entities, most_entities] = self.order.most;
        let count = self.sections.values().map(|s| s.block_entities.len());
        if count.sum::<usize>() as u64 > most_block_entities {
            return Err(Trouble::ManyBlockEntities);
        }
        if self.entities.len() as u64 > most_entities {
            return Err(Trouble::ManyEntities);
        }
        Ok(())
    }

    fn finish(&mut self) -> SearchStep {
        // Each planner call counts its entities anew.
        for (number, entity) in (0..).zip(&mut self.entities) {
            entity.uuid = number;
        }
        let _ = self
            .outcome
            .entities
            .set(std::mem::take(&mut self.entities));
        let sections = std::mem::take(&mut self.sections);
        let bounds = sections.keys().map(|at| at.bounds());
        match bounds.reduce(|all, one| all.union(&one)) {
            Some(bounds) => SearchStep::Go(Operation::Block(Box::new(Put { sections, bounds }))),
            None => SearchStep::Done,
        }
    }
}

impl SearchOperation for Search {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn bytes(&self) -> usize {
        let section = |section: &SectionContent| {
            size_of::<SectionContent>() + section.blocks.indices().map_or(0, size_of_val)
        };
        self.sections.values().map(section).sum()
    }

    fn step(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        self.go_on(chunks, old).unwrap_or_else(|trouble| {
            let _ = self.outcome.trouble.set(trouble);
            SearchStep::Done
        })
    }
}

impl BlockOperation for Put {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        Some(self.sections.keys().map(|at| at.chunk()).collect())
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn compute(&self, at: SectionPos, _: &dyn OldWorld, new: &mut SectionContent) {
        if let Some(section) = self.sections.get(&at) {
            new.blocks.copy_from(&section.blocks);
            new.block_entities.clone_from(&section.block_entities);
        }
    }
}

impl EntityOperation for Spawn {
    fn creates(&self) -> bool {
        true
    }

    fn removed(&mut self) -> Result<Vec<Entity>, RecordError> {
        Ok(Vec::new())
    }

    fn added(&mut self) -> Result<Vec<Entity>, RecordError> {
        let Some(entities) = self.outcome.entities.get() else {
            return Ok(Vec::new());
        };
        let origin = BlockPos::new(0, 0, 0);
        let way = Way {
            pose: Pose::IDENTITY,
            from: origin,
            to: origin,
            area: BlockBox::new(origin, origin).grown(u32::MAX >> 1),
            ids: Some(self.seed),
        };
        way.take(entities).map_err(|error| {
            RecordError::Failed(format!("the data of an entity cannot be used: {error}"))
        })
    }
}

impl fmt::Debug for Search {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Planning").field(&self.order).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::nbt::{Compound, EncodedCompound};
    use crate::sim::{SimClock, SimWorld, states};

    /// Two blocks upon each other with data in the lower one and an entity.
    #[derive(Debug, Default)]
    struct Fake {
        area: Option<BlockBox>,
        /// How often the copy is refused, or not there yet.
        refuses: u32,
        waits: u32,
    }

    fn state(name: &str) -> StateId {
        states().parse(name).unwrap()
    }

    fn data() -> EncodedCompound {
        EncodedCompound::new(&Compound::default()).unwrap()
    }

    impl Planner for Fake {
        fn lay_out(&mut self) -> Result<Option<BlockBox>, Trouble> {
            Ok(self.area)
        }

        fn copy(&mut self, area: BlockBox) -> Result<bool, Trouble> {
            assert!(self.area.is_none_or(|own| own == area));
            if self.refuses > 0 {
                self.refuses -= 1;
                return Err(Trouble::NotLoaded);
            }
            if self.waits > 0 {
                self.waits -= 1;
                return Ok(false);
            }
            Ok(true)
        }

        fn plan(&mut self, at: BlockPos, _: u64) -> Result<Planned, Trouble> {
            let above = at.offset([0, 1, 0]);
            Ok(Planned {
                blocks: vec![(at, state("chest")), (above, state("glass"))],
                block_entities: vec![(at, data()), (at.offset([3, 0, 0]), data())],
                entities: vec![Entity {
                    uuid: 7,
                    pos: [at.x, at.y, at.z].map(f64::from),
                    data: data(),
                }],
            })
        }

        fn unsettled(&self) -> Result<Vec<BlockPos>, Trouble> {
            Ok(vec![BlockPos::new(15, 70, 0), BlockPos::new(15, 60, 0)])
        }
    }

    fn planning(planner: Fake, places: Places) -> Planning {
        Planning {
            planner: Box::new(planner),
            places,
            around: 1,
            heights: -64..=319,
            most: [100, 100],
            random: PositionRandom::new(1),
        }
    }

    /// Runs the search and answers what follows, and how many chunks it read.
    fn run(operation: Operation, world: &SimWorld) -> (Option<Operation>, usize) {
        let Operation::Search(mut search) = operation else {
            unreachable!()
        };
        let (mut chunks, mut read) = (Vec::new(), 0);
        loop {
            match search.whole_step(&chunks, world) {
                SearchStep::Read(next) => {
                    read += next.len();
                    chunks = next;
                }
                SearchStep::Go(next) => return (Some(next), read),
                SearchStep::Done | SearchStep::Again => return (None, read),
            }
        }
    }

    fn world() -> SimWorld {
        SimWorld::new(-4..=19, state("air"), SimClock::default())
    }

    #[test]
    fn a_thing_is_planned_once_its_chunks_are_copied() {
        let planner = Fake {
            refuses: 2,
            waits: 3,
            ..Fake::default()
        };
        let at = BlockPos::new(15, 70, 0);
        let (operation, mut entities, outcome) = planning(planner, Places::At(at)).into_operation();
        let (next, read) = run(operation, &world());
        // The nine chunks, and again each time they had gone.
        assert_eq!(read, 27);
        let Some(Operation::Block(put)) = next else {
            unreachable!()
        };
        let mut new = SectionContent::keep(4);
        put.compute(at.section(), &world(), &mut new);
        assert_eq!(new.blocks.get(at.index()), state("chest"));
        // Data without a block of the thing does not count.
        assert_eq!(new.block_entities.len(), 1);
        assert_eq!(outcome.placed.load(Relaxed), 1);
        assert_eq!(entities.added().unwrap().len(), 1);
        assert_eq!(outcome.trouble.get(), None);
        let unsettled = |at: BlockPos| outcome.unsettled.blocks_in(at.section()).count();
        assert_eq!(unsettled(at), 1);
        assert_eq!(unsettled(BlockPos { y: 60, ..at }), 0);
    }

    #[test]
    fn things_stand_on_the_ground_of_a_shape() {
        let mut world = world();
        for x in 0..20 {
            for z in 0..20 {
                world.set_state(BlockPos::new(x, 64, z), state("stone"));
            }
        }
        let table = states();
        let shape = BlockBox::new(BlockPos::new(-5, 60, 0), BlockPos::new(24, 68, 9));
        let places = Places::Ground {
            shape: Arc::new(shape),
            density: 100.0,
            ground: table.with_fact(crate::common::state::Fact::Solid).clone(),
        };
        let mut order = planning(Fake::default(), places);
        order.most = [200, 200];
        let (operation, mut entities, outcome) = order.into_operation();
        let (Some(Operation::Block(put)), _) = run(operation, &world) else {
            unreachable!()
        };
        assert_eq!(outcome.placed.load(Relaxed), 200);
        assert_eq!(put.bounds().min().y, 64);
        let mut ids: Vec<_> = entities.added().unwrap().iter().map(|e| e.uuid).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 200);
    }

    #[test]
    fn what_is_too_much_is_not_placed() {
        let at = BlockPos::new(0, 70, 0);
        let far = BlockBox::new(at, BlockPos::new(999, 70, 0));
        let beside = Fake {
            area: Some(far),
            ..Fake::default()
        };
        let gone = Fake {
            refuses: 9,
            ..Fake::default()
        };
        for (planner, most, trouble) in [
            (beside, [9, 9], Trouble::TooLarge),
            (gone, [9, 9], Trouble::NotLoaded),
            (Fake::default(), [0, 9], Trouble::ManyBlockEntities),
            (Fake::default(), [9, 0], Trouble::ManyEntities),
        ] {
            let mut order = planning(planner, Places::At(at));
            order.most = most;
            let (operation, mut entities, outcome) = order.into_operation();
            assert!(run(operation, &world()).0.is_none());
            assert_eq!(outcome.trouble.get(), Some(&trouble));
            assert_eq!(entities.added().unwrap().len(), 0);
        }
    }
}
