//! Finding the outlines that `/brush spline -o` joins.

use std::sync::{Arc, OnceLock};

use super::{Reach, SearchOperation, SearchStep};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::shape::Outline;
use crate::common::state::StateSet;
use crate::world::OldWorld;

/// The blocks a step goes on by at most.
const BLOCKS_AT_ONCE: usize = 256;
/// An outline has at most so many blocks. No setting: it bounds the memory and the time a hull takes.
const MOST_BLOCKS: usize = 16_384;

/// Why blocks are no outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoOutline {
    /// More than two ways lead on from this block.
    Branches(BlockPos),
    /// It leaves the area or has too many blocks.
    TooLarge,
}

/// What came of it.
pub type FoundOutline = Arc<OnceLock<Result<Outline, NoOutline>>>;

/// Follows the line or loop that a block is part of, also over edges and corners.
#[derive(Debug)]
pub struct Trace {
    from: BlockPos,
    /// Nothing outside is looked at.
    area: BlockBox,
    /// The blocks it goes through.
    kind: StateSet,
    /// The blocks so far, in their order. Turned around once, at the first end.
    blocks: Vec<BlockPos>,
    has_turned: bool,
    /// The blocks that can be read at the moment.
    known: Option<BlockBox>,
    found: FoundOutline,
}

impl Trace {
    /// Follows the blocks of a `kind` from one of them, as far as they lie in `area`.
    pub fn new(from: BlockPos, area: BlockBox, kind: StateSet) -> (Self, FoundOutline) {
        let found = FoundOutline::default();
        let trace = Self {
            from,
            area,
            kind,
            blocks: Vec::new(),
            has_turned: false,
            known: None,
            found: Arc::clone(&found),
        };
        (trace, found)
    }

    /// The blocks that come before and after one: those it touches, except where a shorter way
    /// leads over a third one, as at the corners of a square. `None` if there are more than two.
    fn beside(&self, at: BlockPos, old: &dyn OldWorld) -> Option<Vec<BlockPos>> {
        let is_kind = |at| old.state(at).is_some_and(|state| self.kind.contains(state));
        let near: Vec<BlockPos> = offsets()
            .map(|offset| at.offset(offset))
            .filter(|&near| is_kind(near))
            .collect();
        let is_direct = |to: &&BlockPos| {
            let way = way(at, **to);
            let mut over = near.iter().filter(|over| over != to);
            !over.any(|&over| self::way(at, over) < way && self::way(over, **to) < way)
        };
        let direct: Vec<BlockPos> = near.iter().filter(is_direct).copied().collect();
        (direct.len() <= 2).then_some(direct)
    }

    /// Goes on by a block. An answer ends it.
    fn go_on(&mut self, old: &dyn OldWorld) -> Option<Result<Outline, NoOutline>> {
        let own = self.blocks.last().copied().unwrap_or(self.from);
        let Some(beside) = self.beside(own, old) else {
            return Some(Err(NoOutline::Branches(own)));
        };
        if self.blocks.is_empty() {
            self.blocks.push(own);
        }
        let before = self.blocks.len().checked_sub(2).map(|at| self.blocks[at]);
        let mut next = beside.into_iter().filter(|&at| Some(at) != before);
        let next = if self.has_turned && self.blocks.len() == 1 {
            // The first block is an end itself.
            None
        } else {
            next.next()
        };
        match next {
            Some(next) if self.blocks.len() > 2 && self.blocks.first() == Some(&next) => {
                self.finish(true)
            }
            Some(next) if self.area.contains(next) && self.blocks.len() < MOST_BLOCKS => {
                self.blocks.push(next);
                None
            }
            Some(_) => Some(Err(NoOutline::TooLarge)),
            None if self.has_turned => self.finish(false),
            None => {
                // On from the clicked block in the other direction.
                self.has_turned = true;
                self.blocks.reverse();
                None
            }
        }
    }

    fn finish(&mut self, is_loop: bool) -> Option<Result<Outline, NoOutline>> {
        Outline::new(std::mem::take(&mut self.blocks), is_loop).map(Ok)
    }
}

impl SearchOperation for Trace {
    fn bounds(&self) -> BlockBox {
        self.area
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn holds_others(&self) -> bool {
        false
    }

    fn bytes(&self) -> usize {
        self.blocks.capacity() * size_of::<BlockPos>()
    }

    fn step(&mut self, _: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        for _ in 0..BLOCKS_AT_ONCE {
            let own = self.blocks.last().copied().unwrap_or(self.from);
            let needed = BlockBox::new(own, own).grown(1);
            let is_known = |known: BlockBox| known.intersection(&needed) == Some(needed);
            if !self.known.is_some_and(is_known) {
                let near = needed.grown(15);
                let (low, high) = (near.min().section(), near.max().section());
                self.known = Some(low.bounds().union(&high.bounds()));
                return SearchStep::Read(near.chunks().collect());
            }
            if let Some(found) = self.go_on(old) {
                let _ = self.found.set(found);
                return SearchStep::Done;
            }
        }
        SearchStep::Again
    }
}

/// The places around a block.
fn offsets() -> impl Iterator<Item = [i32; 3]> {
    let all = (-1..=1).flat_map(|y| (-1..=1).flat_map(move |z| (-1..=1).map(move |x| [x, y, z])));
    all.filter(|&offset| offset != [0; 3])
}

/// Orders the ways between blocks by their length, equal ones by their ends, the same from both.
/// Blocks that do not touch are farther than all that do.
fn way(from: BlockPos, to: BlockPos) -> (u64, [i32; 3], [i32; 3]) {
    let [a, b] = [from, to].map(|at| [at.x, at.y, at.z]);
    let ways = a.iter().zip(b).map(|(&a, b)| u64::from(a.abs_diff(b)));
    let length = ways
        .map(|way| way.saturating_mul(way))
        .fold(0, u64::saturating_add);
    (length, a.min(b), a.max(b))
}
