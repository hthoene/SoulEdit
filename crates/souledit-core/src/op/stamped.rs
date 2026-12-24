//! Whole builds in place of single blocks, for `#fullcopy`.
//!
//! The pattern puts a [stamp](StateId::stamp) at each place, and the operation runs as with any block.
//! What it has computed then goes through a [`Stamper`], a stage like that of a transform: it finds the
//! stamps in reach of a chunk and puts the parts of their builds into it.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use super::{Operation, Reach, SearchOperation, SearchStep};
use crate::clipboard::{Filter, HeldClipboard, put};
use crate::common::biome::BiomeId;
use crate::common::context::Tile;
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shared::{Failure, Message, Shared};
use crate::common::state::{Axis, Fact, StateId, StateTable, Turn};
use crate::parse::MAX_DISTANCE;
use crate::pattern::gather::copy_blocks;
use crate::transform::{Changes, Step, Transform, TransformPlan};
use crate::world::OldWorld;

/// So many builds are put into a chunk in one job, where jobs have to be short.
const AT_ONCE: usize = 32;

/// The builds of files and folders that the texts of a brush or an edit name. They are read when an
/// edit first needs them and stay as long as this.
#[derive(Clone, Debug, Default)]
pub struct Builds(Arc<Mutex<Vec<Arc<Named>>>>);

/// The builds of a file or of all files in a folder.
#[derive(Debug)]
pub struct Named {
    /// The name as typed.
    pub name: String,
    read: OnceLock<Arc<[HeldClipboard]>>,
}

/// Which builds a pattern puts at its places, and how.
#[derive(Clone, Debug)]
pub struct Stamp {
    /// The file or folder; `None` for the clipboard.
    pub from: Option<Arc<Named>>,
    /// Whether each one turns by a random quarter turn.
    pub rotate: bool,
    /// Whether each one is mirrored or not at random, along x as along z.
    pub flip: bool,
    /// Decides which one a place gets and how it is turned.
    pub random: PositionRandom,
}

/// Why builds cannot be placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StampError {
    /// One is longer than this along an axis.
    TooLarge(u32),
    /// One lies further than [`MAX_DISTANCE`] from the block it is placed at.
    TooFar,
}

/// Puts builds where a pattern has left stamps. Of all that comes to lie on one block, builds and blocks
/// alike, the one wins whose place is the last in the order of x, z and y.
#[derive(Debug)]
pub struct Stamper {
    /// For each stamp the builds with their turns.
    stamps: Vec<(PositionRandom, Vec<Build>)>,
    /// A box around the place and all builds, counted from the place.
    around: BlockBox,
    /// So many blocks all builds of the edit may have together, their air included.
    most_blocks: (u64, Message),
    counted: Mutex<Counted>,
    /// Chunks that are not done yet, where jobs have to be short.
    begun: Mutex<HashMap<ChunkPos, Work>>,
    shared: Arc<Shared>,
}

#[derive(Debug)]
struct Build {
    tile: Box<dyn Tile>,
    /// Counted from the block it is placed at.
    area: BlockBox,
}

#[derive(Debug, Default)]
struct Counted {
    chunks: HashSet<ChunkPos>,
    blocks: u64,
}

/// What there is to do for a chunk.
#[derive(Debug, Default)]
struct Work {
    /// The builds in reach: their places with the numbers of stamp and build, the one that wins first.
    places: Vec<(BlockPos, usize, usize)>,
    done: usize,
    /// For each section the blocks that nothing came to lie on yet, and those that get a block of their
    /// own.
    sections: Vec<(BlockSet, BlockSet)>,
    /// What is done of the sections if it is kept from job to job.
    new: Vec<SectionContent>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The order in which places win, the last one over all others.
const fn rank(at: BlockPos) -> (i32, i32, i32) {
    (at.x, at.z, at.y)
}

/// The places from which something in `around` reaches into a box.
fn reaching(around: &BlockBox, of: &BlockBox) -> BlockBox {
    let (low, high) = (around.max(), around.min());
    BlockBox::new(
        of.min().offset([-low.x, -low.y, -low.z]),
        of.max().offset([-high.x, -high.y, -high.z]),
    )
}

/// A box counted from a block, in the world.
fn at_place(of: &BlockBox, at: BlockPos) -> BlockBox {
    let by = [at.x, at.y, at.z];
    BlockBox::new(of.min().offset(by), of.max().offset(by))
}

impl Builds {
    /// Those with a name; the same ones for each text that names them.
    pub fn named(&self, name: &str) -> Arc<Named> {
        let mut all = lock(&self.0);
        if let Some(known) = all.iter().find(|builds| builds.name == name) {
            return Arc::clone(known);
        }
        let new = Arc::new(Named {
            name: name.to_owned(),
            read: OnceLock::new(),
        });
        all.push(Arc::clone(&new));
        new
    }
}

impl Named {
    /// The builds, once somebody has read them.
    pub fn get(&self) -> Option<Arc<[HeldClipboard]>> {
        self.read.get().cloned()
    }

    /// Notes what was read. Whoever comes first counts.
    pub fn fill(&self, builds: Arc<[HeldClipboard]>) {
        let _ = self.read.set(builds);
    }
}

impl Stamp {
    /// All ways in which it turns a build.
    fn turns(&self) -> Vec<Turn> {
        let quarters = if self.rotate { 4 } else { 1 };
        let mut turns: Vec<_> = (0..quarters).map(|n| Turn::around(Axis::Y, n)).collect();
        // With quarter turns, one mirror gives all there is.
        let mirrors: &[Axis] = match (self.flip, self.rotate) {
            (false, _) => &[],
            (true, true) => &[Axis::X],
            (true, false) => &[Axis::X, Axis::Z],
        };
        for &axis in mirrors {
            let mirrored: Vec<_> = turns.iter().map(|t| t.then(Turn::mirror(axis))).collect();
            turns.extend(mirrored);
        }
        turns
    }
}

impl Stamper {
    /// For the stamps of an edit in the order of their numbers, each with its builds: at most
    /// `longest` blocks along each axis, and at most so many blocks in the whole edit; the message says
    /// that there are more.
    pub fn new(
        stamps: &[(Stamp, Arc<[HeldClipboard]>)],
        (longest, most_blocks): (u32, (u64, Message)),
        states: &Arc<StateTable>,
        shared: Arc<Shared>,
    ) -> Result<Self, StampError> {
        let here = BlockPos::new(0, 0, 0);
        let mut around = BlockBox::new(here, here);
        let farthest = around.grown(MAX_DISTANCE.unsigned_abs());
        let mut all = Vec::new();
        for (stamp, builds) in stamps {
            let mut turned = Vec::new();
            for turn in stamp.turns() {
                for held in &**builds {
                    let held = held.turned(turn);
                    let area = held.bounds_at(here);
                    if area.size().into_iter().any(|length| length > longest) {
                        return Err(StampError::TooLarge(longest));
                    }
                    if !farthest.contains(area.min()) || !farthest.contains(area.max()) {
                        return Err(StampError::TooFar);
                    }
                    around = around.union(&area);
                    let filter = Filter {
                        skipped: states.with_fact(Fact::Air).clone(),
                        ..Filter::default()
                    };
                    let tile = held.tile(states, filter);
                    turned.push(Build { tile, area });
                }
            }
            all.push((stamp.random, turned));
        }
        Ok(Self {
            stamps: all,
            around,
            most_blocks,
            counted: Mutex::default(),
            begun: Mutex::default(),
            shared,
        })
    }

    /// The number of the build that a place gets.
    fn pick(&self, stamp: u8, at: BlockPos) -> Option<(usize, usize)> {
        let stamp = usize::from(stamp);
        let (random, builds) = self.stamps.get(stamp)?;
        let share = u128::from(random.at(at)) * builds.len() as u128;
        let number = usize::try_from(share >> 64).ok()?;
        (number < builds.len()).then_some((stamp, number))
    }

    /// Adds the blocks of the builds that a chunk begins, unless somebody has. `false` if there are too
    /// many.
    fn count(&self, chunk: ChunkPos, blocks: u64) -> bool {
        let mut counted = lock(&self.counted);
        if counted.chunks.insert(chunk) {
            counted.blocks = counted.blocks.saturating_add(blocks);
        }
        counted.blocks <= self.most_blocks.0
    }

    /// Finds what comes to lie in the sections of a chunk with these heights.
    fn begin(&self, at: ChunkPos, from: &Changes, heights: impl Iterator<Item = i32>) -> Work {
        let sections: Vec<_> = heights.map(|y| at.section(y)).collect();
        let (Some(low), Some(high)) = (sections.first(), sections.last()) else {
            return Work::default();
        };
        let near = BlockBox::new(low.bounds().min(), high.bounds().max());
        let near = reaching(&self.around, &near);
        let mut work = Work {
            sections: vec![(BlockSet::FULL, BlockSet::EMPTY); sections.len()],
            ..Work::default()
        };
        let mut buffer = SectionContent::keep(0);
        let mut blocks: HashMap<ChunkPos, u64> = HashMap::new();
        for (there, packed) in from.sections() {
            let own = sections.iter().position(|&section| section == there);
            let palette = packed.blocks.palette();
            let has_stamps = palette.iter().any(|state| state.as_stamp().is_some());
            if own.is_none() && !has_stamps {
                continue;
            }
            packed.unpack_into(&mut buffer);
            if let Some(own) = own {
                let is_block =
                    |state: StateId| state != StateId::KEEP && state.as_stamp().is_none();
                work.sections[own].1 = buffer.blocks.blocks_where(is_block);
            }
            if !has_stamps {
                continue;
            }
            let own = blocks.entry(there.chunk()).or_default();
            for block in buffer
                .blocks
                .blocks_where(|state| state.as_stamp().is_some())
                .iter()
            {
                let place = there.block(block);
                let stamp = buffer.blocks.get(block).as_stamp();
                let Some((stamp, number)) = stamp.and_then(|stamp| self.pick(stamp, place)) else {
                    continue;
                };
                *own += self.stamps[stamp].1[number].area.volume();
                if near.contains(place) {
                    work.places.push((place, stamp, number));
                }
            }
        }
        for (chunk, blocks) in blocks {
            if !self.count(chunk, blocks) {
                let too_many = self.most_blocks.1.clone();
                self.shared.fail(Failure::Builds(Box::new(too_many)));
                return Work::default();
            }
        }
        work.places
            .sort_unstable_by_key(|&(place, ..)| std::cmp::Reverse(rank(place)));
        work
    }

    /// Puts up to so many builds into the sections of a chunk.
    fn put(&self, at: ChunkPos, work: &mut Work, most: usize, new: &mut [SectionContent]) {
        let end = work.places.len().min(work.done.saturating_add(most));
        for &(place, stamp, number) in &work.places[work.done..end] {
            let build = &self.stamps[stamp].1[number];
            let area = at_place(&build.area, place);
            let mut is_open = false;
            for ((open, blocks), new) in work.sections.iter_mut().zip(&mut *new) {
                if open.is_empty() {
                    continue;
                }
                is_open = true;
                let at = at.section(new.y);
                let mut set = BlockSet::from_box(at, &area);
                set.intersect(open);
                let mut later = set.clone();
                later.intersect(blocks);
                if !later.is_empty() {
                    let wins = |&block: &_| rank(at.block(block)) > rank(place);
                    set.subtract(&later.iter().filter(wins).collect());
                }
                if set.is_empty() {
                    continue;
                }
                if let Err(error) = put(&*build.tile, area.min(), (at, &set), new) {
                    self.shared.fail(Failure::Clipboard(error.to_string()));
                }
                open.subtract(&new.blocks.blocks_where(|state| state != StateId::KEEP));
            }
            if !is_open || self.shared.failure().is_some() {
                work.done = work.places.len();
                return;
            }
        }
        work.done = end;
    }
}

/// Puts the blocks of their own where no build came to lie, and all biomes.
fn put_blocks(at: ChunkPos, from: &Changes, work: &Work, new: &mut [SectionContent]) {
    let mut buffer = SectionContent::keep(0);
    for ((open, blocks), new) in work.sections.iter().zip(new) {
        let Some(packed) = from.section(at.section(new.y)) else {
            continue;
        };
        packed.unpack_into(&mut buffer);
        let mut set = blocks.clone();
        set.intersect(open);
        if !set.is_empty() {
            let old = (&buffer.blocks, &buffer.block_entities[..]);
            copy_blocks(old, &set, |block| block, Some, new);
        }
        if let Some(biomes) = &buffer.biomes
            && biomes.as_uniform() != Some(BiomeId::KEEP)
        {
            new.biomes_mut().copy_from(biomes);
        }
    }
}

impl Transform for Stamper {
    fn target(&self, of: &BlockBox) -> BlockBox {
        let (low, high) = (self.around.min(), self.around.max());
        BlockBox::new(
            of.min().offset([low.x, low.y, low.z]),
            of.max().offset([high.x, high.y, high.z]),
        )
    }

    fn source(&self, of: &BlockBox) -> BlockBox {
        reaching(&self.around, of)
    }

    fn farthest(&self, _: &BlockBox) -> u32 {
        let (low, high) = (self.around.min(), self.around.max());
        let ways = [low.x, low.y, low.z, high.x, high.y, high.z].map(i32::unsigned_abs);
        ways.into_iter().max().unwrap_or(0)
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn prepare(&self, at: ChunkPos, from: &Changes, heights: RangeInclusive<i32>) -> bool {
        let begun = lock(&self.begun).remove(&at);
        let (work, goes_on) = match begun {
            None => {
                let mut work = self.begin(at, from, heights.clone());
                work.new = heights.map(SectionContent::keep).collect();
                (work, true)
            }
            Some(mut work) => {
                let goes_on = work.done < work.places.len();
                if goes_on {
                    let mut new = std::mem::take(&mut work.new);
                    self.put(at, &mut work, AT_ONCE, &mut new);
                    work.new = new;
                }
                (work, goes_on)
            }
        };
        lock(&self.begun).insert(at, work);
        goes_on
    }

    fn gather(&self, at: ChunkPos, from: &Changes, _: &dyn OldWorld, new: &mut [SectionContent]) {
        let begun = lock(&self.begun).remove(&at);
        let mut work = begun.unwrap_or_else(|| self.begin(at, from, new.iter().map(|new| new.y)));
        // It was begun with all sections of the bounds, also those outside of the world.
        let begun = std::mem::take(&mut work.new);
        if let Some(first) = begun
            .iter()
            .position(|begun| Some(begun.y) == new.first().map(|new| new.y))
        {
            work.sections.drain(..first);
            for (new, begun) in new.iter_mut().zip(begun.into_iter().skip(first)) {
                *new = begun;
            }
        }
        self.put(at, &mut work, usize::MAX, new);
        put_blocks(at, from, &work, new);
    }
}

impl Operation {
    /// The same operation with builds in place of the stamps of its patterns. `heights` are those of the
    /// blocks of the world.
    #[must_use]
    pub fn stamped(self, stamper: Stamper, heights: &RangeInclusive<i32>) -> Self {
        self.moved(&TransformPlan(Step::One(Arc::new(stamper))), heights)
    }

    /// The same if the builds are still to be read. `bounds` are all blocks they may reach.
    #[must_use]
    pub fn stamped_once_read(
        self,
        read: ReadBuilds,
        (bounds, heights): (BlockBox, RangeInclusive<i32>),
        shared: Arc<Shared>,
    ) -> Self {
        Self::Search(Box::new(Late {
            operation: Some(self),
            read: Mutex::new(read),
            bounds,
            heights,
            shared,
        }))
    }
}

/// Goes on with the reading for a millisecond or two; answers once it is over, or says why there are no
/// builds.
pub type ReadBuilds = Box<dyn FnMut() -> Result<Option<Stamper>, Message> + Send>;

/// An operation that begins once its builds are there.
struct Late {
    operation: Option<Operation>,
    /// Never waited for: only one step runs at a time.
    read: Mutex<ReadBuilds>,
    bounds: BlockBox,
    heights: RangeInclusive<i32>,
    shared: Arc<Shared>,
}

impl SearchOperation for Late {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn reach(&self) -> Reach {
        self.operation
            .as_ref()
            .map_or(Reach::NONE, Operation::reach)
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn step(&mut self, _: &[ChunkPos], _: &dyn OldWorld) -> SearchStep {
        let read = self.read.get_mut().unwrap_or_else(PoisonError::into_inner);
        match read() {
            Ok(None) => SearchStep::Again,
            Ok(Some(stamper)) => {
                let operation = self.operation.take();
                operation.map_or(SearchStep::Done, |operation| {
                    SearchStep::Go(operation.stamped(stamper, &self.heights))
                })
            }
            Err(what) => {
                self.shared.fail(Failure::Builds(Box::new(what)));
                SearchStep::Done
            }
        }
    }
}

impl fmt::Debug for Late {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Late")
            .field("operation", &self.operation)
            .field("bounds", &self.bounds)
            .finish_non_exhaustive()
    }
}
