//! Spreading from block to block: `//sel fuzzy`, and every command that works on connected
//! blocks.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::{self, Debug};
use std::sync::Arc;

use super::{CHUNKS_AT_ONCE, Operation, Reach, SearchOperation, SearchStep, Walk};
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::BlockSet;
use crate::common::shape::{FoundBlocks, Shape};
use crate::common::shared::{Failure, Shared};
use crate::common::state::{Direction, StateTable};
use crate::mask::{Mask, States};
use crate::world::OldWorld;

/// A flood in at most so many chunks reads them all at once instead of one ring after another.
const SMALL: usize = 16;

/// So many sections are entered in a step.
const SECTIONS_AT_ONCE: usize = 32;

/// What spreads where. [`then`](Self::then) makes an operation of it.
#[derive(Debug)]
pub struct Flood {
    /// Where it starts. Blocks it cannot enter are no start.
    pub start: Arc<dyn Shape>,
    /// What it never leaves.
    pub within: Arc<dyn Shape>,
    /// The blocks it enters.
    pub through: Through,
    /// The steps it takes.
    pub steps: Steps,
    /// The most blocks it reaches. It stops at exactly this number.
    pub limit: u64,
    /// Whether later edits inside `within` wait until it is over.
    pub holds_others: bool,
    /// That of the context the mask was read with.
    pub shared: Arc<Shared>,
}

/// The blocks a flood enters.
#[derive(Debug)]
pub enum Through {
    /// Those that match.
    Matching(Box<dyn Mask>),
    /// Those of the same kind as the lowest corner of the start.
    SameKind(Arc<StateTable>),
}

/// The steps from a block to the next ones.
#[derive(Clone, Copy, Debug)]
pub enum Steps {
    /// To the blocks on these sides.
    Sides(&'static [Direction]),
    /// To all 26 blocks around.
    Around,
}

/// What a flood reached.
#[derive(Debug)]
pub struct Reached {
    /// The blocks, `None` if it did not even start.
    pub blocks: Option<FoundBlocks>,
    /// Whether it stopped at its limit.
    pub is_cut: bool,
}

type Then = Box<dyn FnOnce(Reached) -> Option<Operation> + Send + Sync>;

/// A flood on its way.
struct Spreading {
    flood: Flood,
    then: Option<Then>,
    /// The sections in which it starts, until it has entered them.
    starts: Option<Box<dyn Iterator<Item = SectionPos> + Send + Sync>>,
    walk: Walk,
    /// Whether the chunks of this step are known, and it spreads in them.
    is_in_step: bool,
    /// Known once the kind of the first block is.
    kind: Option<States>,
    sections: HashMap<SectionPos, Open>,
    /// Chunks that are read, or cannot be.
    known: HashSet<ChunkPos>,
    /// Blocks that steps from other sections lead to, for each section in `next` or `beyond`.
    entered: HashMap<SectionPos, BlockSet>,
    next: VecDeque<SectionPos>,
    /// Sections in chunks that are not known yet.
    beyond: VecDeque<SectionPos>,
    count: u64,
}

/// A section with blocks to enter.
struct Open {
    /// Blocks not reached yet.
    free: BlockSet,
    reached: BlockSet,
}

impl Flood {
    /// The search. `then` gets what it reached, in the background, and answers what to do with it.
    pub fn then(
        self,
        then: impl FnOnce(Reached) -> Option<Operation> + Send + Sync + 'static,
    ) -> Operation {
        let area = self.start.bounds().intersection(&self.within.bounds());
        let starts = area.into_iter().flat_map(|area| {
            let chunks = area.chunks();
            chunks.flat_map(move |chunk| area.section_heights().map(move |y| chunk.section(y)))
        });
        Operation::Search(Box::new(Spreading {
            starts: Some(Box::new(starts)),
            walk: Walk::default(),
            is_in_step: false,
            flood: self,
            then: Some(Box::new(then)),
            kind: None,
            sections: HashMap::new(),
            known: HashSet::new(),
            entered: HashMap::new(),
            next: VecDeque::new(),
            beyond: VecDeque::new(),
            count: 0,
        }))
    }
}

impl Steps {
    /// The blocks one step away from `blocks`, by the distance of their section. The first entry
    /// is the section itself.
    pub(super) fn from(self, blocks: &BlockSet) -> Vec<([i32; 3], BlockSet)> {
        match self {
            Self::Sides(sides) => {
                let mut here = BlockSet::EMPTY;
                for &side in sides {
                    here.unite(&blocks.stepped(side));
                }
                let beyond = sides
                    .iter()
                    .map(|&side| (side.offset(), blocks.leaving(side)));
                [([0; 3], here)].into_iter().chain(beyond).collect()
            }
            Self::Around => {
                let mut all = vec![([0; 3], blocks.clone())];
                for pair in [
                    [Direction::East, Direction::West],
                    [Direction::South, Direction::North],
                    [Direction::Up, Direction::Down],
                ] {
                    for at in 0..all.len() {
                        let (offset, from) = all[at].clone();
                        for side in pair {
                            all[at].1.unite(&from.stepped(side));
                            let step = side.offset();
                            let offset = std::array::from_fn(|axis| offset[axis] + step[axis]);
                            all.push((offset, from.leaving(side)));
                        }
                    }
                }
                all
            }
        }
    }

    /// Lets `from` spread through `free` inside a section.
    fn fill(self, from: &mut BlockSet, free: &BlockSet) {
        loop {
            let mut next = match self {
                Self::Sides(sides) => {
                    let mut next = from.clone();
                    for &side in sides {
                        next.unite(&from.stepped(side));
                    }
                    next
                }
                Self::Around => self.from(from).swap_remove(0).1,
            };
            next.intersect(free);
            if next == *from {
                return;
            }
            *from = next;
        }
    }
}

impl Spreading {
    /// Finds out which blocks of a section can be entered.
    fn learn(&mut self, at: SectionPos, old: &dyn OldWorld) {
        if let Through::SameKind(table) = &self.flood.through
            && self.kind.is_none()
        {
            let first = old.state(self.flood.start.bounds().min());
            let states = first
                .and_then(|state| table.block_of(state))
                .into_iter()
                .flat_map(|block| block.states().filter_map(|n| table.state(n)));
            self.kind = Some(States::new(states.collect(), table));
        }
        self.known.insert(at.chunk());
        // Neither loaded nor inside the world.
        if old.section(at).is_none() {
            return;
        }
        let mut free = self.flood.within.blocks_in(at);
        if free.is_empty() {
            return;
        }
        match (&self.flood.through, &self.kind) {
            (Through::Matching(mask), _) => mask.retain(at, old, &mut free),
            (Through::SameKind(_), Some(kind)) => kind.retain(at, old, &mut free),
            (Through::SameKind(_), None) => return,
        }
        if !free.is_empty() {
            let reached = BlockSet::EMPTY;
            self.sections.insert(at, Open { free, reached });
        }
    }

    /// Remembers that steps lead to blocks of a section.
    fn enter(&mut self, at: SectionPos, mut blocks: BlockSet) {
        let is_known = self.known.contains(&at.chunk());
        match self.sections.get(&at) {
            Some(open) => blocks.intersect(&open.free),
            None if is_known => return,
            None => blocks.intersect(&self.flood.within.blocks_in(at)),
        }
        if blocks.is_empty() {
            return;
        }
        if let Some(entered) = self.entered.get_mut(&at) {
            return entered.unite(&blocks);
        }
        self.entered.insert(at, blocks);
        if is_known {
            self.next.push_back(at);
        } else {
            self.beyond.push_back(at);
        }
    }

    /// Spreads through the next sections of the known chunks. Answers whether the limit is reached.
    fn spread(&mut self) -> bool {
        for _ in 0..SECTIONS_AT_ONCE {
            let Some(at) = self.next.pop_front() else {
                return false;
            };
            let (Some(mut blocks), Some(open)) =
                (self.entered.remove(&at), self.sections.get_mut(&at))
            else {
                continue;
            };
            blocks.intersect(&open.free);
            if blocks.is_empty() {
                continue;
            }
            self.flood.steps.fill(&mut blocks, &open.free);
            let left = self.flood.limit - self.count;
            let count = u64::from(blocks.count());
            let is_cut = count > left;
            if is_cut {
                let left = usize::try_from(left).unwrap_or(usize::MAX);
                blocks = blocks.iter().take(left).collect();
            }
            self.count += count.min(left);
            open.free.subtract(&blocks);
            open.reached.unite(&blocks);
            if is_cut {
                return true;
            }
            for (step, blocks) in self.flood.steps.from(&blocks).into_iter().skip(1) {
                if !blocks.is_empty() {
                    self.enter(at.offset(step), blocks);
                }
            }
        }
        false
    }

    /// The next chunks to read, those first that were reached first.
    fn missing(&self) -> Vec<ChunkPos> {
        let mut chunks = Vec::new();
        for chunk in self.beyond.iter().map(|at| at.chunk()) {
            if chunks.len() == CHUNKS_AT_ONCE {
                break;
            }
            if !chunks.contains(&chunk) {
                chunks.push(chunk);
            }
        }
        chunks
    }

    /// Enters the next sections in which it starts. Answers whether that were all.
    fn begin(&mut self) -> bool {
        let next: Vec<_> = match &mut self.starts {
            Some(starts) => starts.take(SECTIONS_AT_ONCE).collect(),
            None => return true,
        };
        for &at in &next {
            self.enter(at, self.flood.start.blocks_in(at));
        }
        next.len() < SECTIONS_AT_ONCE
    }

    /// The chunks to read first.
    fn first(&self) -> Vec<ChunkPos> {
        let chunks = self.flood.within.bounds().chunks().take(SMALL + 1);
        let all: Vec<_> = chunks.collect();
        if self.beyond.is_empty() || all.len() > SMALL {
            self.missing()
        } else {
            all
        }
    }
}

impl SearchOperation for Spreading {
    fn bounds(&self) -> BlockBox {
        self.flood.within.bounds()
    }

    fn reach(&self) -> Reach {
        match &self.flood.through {
            Through::Matching(mask) => mask.reach(),
            Through::SameKind(_) => Reach::NONE,
        }
    }

    fn holds_others(&self) -> bool {
        self.flood.holds_others
    }

    fn failure(&self) -> Option<&Failure> {
        self.flood.shared.failure()
    }

    fn bytes(&self) -> usize {
        self.sections.capacity() * size_of::<(SectionPos, Open)>()
            + self.entered.capacity() * size_of::<(SectionPos, BlockSet)>()
    }

    fn step(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        let missing = if chunks.is_empty() {
            if !self.begin() {
                return SearchStep::Again;
            }
            self.starts = None;
            self.first()
        } else {
            if !self.is_in_step {
                let heights = self.flood.within.bounds().section_heights();
                if let Some(at) = self.walk.next(chunks, &heights) {
                    self.learn(at, old);
                    return SearchStep::Again;
                }
                self.is_in_step = true;
                let known = &self.known;
                let (next, beyond) = std::mem::take(&mut self.beyond)
                    .into_iter()
                    .partition(|at| known.contains(&at.chunk()));
                (self.next, self.beyond) = (next, beyond);
            }
            if self.spread() {
                return self.finish(true);
            }
            if !self.next.is_empty() {
                return SearchStep::Again;
            }
            self.is_in_step = false;
            self.missing()
        };
        if missing.is_empty() {
            return self.finish(false);
        }
        SearchStep::Read(missing)
    }
}

impl Spreading {
    fn finish(&mut self, is_cut: bool) -> SearchStep {
        let sections = std::mem::take(&mut self.sections).into_iter();
        let reached = Reached {
            blocks: FoundBlocks::new(sections.map(|(at, open)| (at, open.reached))),
            is_cut,
        };
        let next = self.then.take().and_then(|then| then(reached));
        next.map_or(SearchStep::Done, SearchStep::Go)
    }
}

impl Debug for Spreading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Spreading")
            .field("flood", &self.flood)
            .field("count", &self.count)
            .finish_non_exhaustive()
    }
}
