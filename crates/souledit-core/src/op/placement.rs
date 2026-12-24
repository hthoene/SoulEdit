//! Things that start at one block and reach beyond the chunk it is in: trees, ores, scattered
//! blocks.

use std::collections::HashMap;
use std::fmt::{self, Debug};
use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{ColumnOperation, Operation, Reach};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::section::SectionContent;
use crate::common::shared::Failure;
use crate::common::state::StateId;
use crate::world::OldWorld;

/// An operation that puts things at places of its choice. Called in the background, several
/// chunks at once, once for each chunk.
pub trait PlacementOperation: Debug + Send + Sync {
    /// Those of a chunk that are not put yet.
    type Things: Send;

    /// Where things may start.
    fn bounds(&self) -> BlockBox;

    /// How many blocks a thing reaches at most beyond the chunk it starts in and, up and down,
    /// beyond the bounds.
    fn spread(&self) -> u32;

    /// What finding out about a chunk reads besides it.
    fn reach(&self) -> Reach;

    /// What went wrong while it was computed. The engine then ends the edit.
    fn failure(&self) -> Option<&Failure> {
        None
    }

    /// Finds all things that start in a chunk.
    fn find(&self, at: ChunkPos, old: &dyn OldWorld) -> Self::Things;

    /// Puts the next of them; `false` if none was left. Things do not see each other, only the
    /// world before the edit; where two of them put the same block the later one wins, and of two
    /// chunks the one further south and then east.
    fn place(&self, things: &mut Self::Things, old: &dyn OldWorld, out: &mut Placed) -> bool;
}

/// The blocks of the things that start in a chunk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placed {
    firm: Vec<(BlockPos, StateId)>,
    /// Those that give way.
    loose: Vec<(BlockPos, StateId)>,
}

/// Up to so many chunks in which things start everything around them is read at once. Otherwise
/// each chunk they reach is computed from what lies around the starts it can see, which bounds
/// the memory but reads far beyond a small edit.
const FEW_STARTS: usize = 16;

/// Brings the things of a [`PlacementOperation`] into the chunks they reach.
struct Placement<O: PlacementOperation> {
    operation: O,
    /// The things of chunks that others still need.
    chunks: Mutex<HashMap<ChunkPos, Arc<Start<O::Things>>>>,
}

/// A chunk in which things start.
struct Start<T> {
    plan: Mutex<Plan<T>>,
    /// So many chunks still need them.
    readers: Mutex<u32>,
}

/// How far the things of a chunk are.
enum Plan<T> {
    /// Nobody has needed them yet.
    Open,
    Begun(T, Placed),
    Done(Placed),
}

impl Operation {
    /// An operation that puts things at places of its choice.
    pub fn placement(operation: impl PlacementOperation + 'static) -> Self {
        Self::Column(Box::new(Placement {
            operation,
            chunks: Mutex::default(),
        }))
    }
}

impl Placed {
    /// Puts a block. What is beyond the declared spread is lost.
    pub fn put(&mut self, at: BlockPos, state: StateId) {
        self.firm.push((at, state));
    }

    /// Puts a block that gives way to those of other things put with [`put`](Self::put), whatever
    /// their order, such as leaves to a trunk.
    pub fn put_loosely(&mut self, at: BlockPos, state: StateId) {
        self.loose.push((at, state));
    }
}

/// The chunks a box touches along x and along z.
fn chunks_of(area: &BlockBox) -> [RangeInclusive<i32>; 2] {
    let (min, max) = (area.min().section(), area.max().section());
    [min.x..=max.x, min.z..=max.z]
}

/// The part of a range up to `by` away from `at`.
fn near(range: &RangeInclusive<i32>, at: i32, by: i32) -> RangeInclusive<i32> {
    (*range.start()).max(at.saturating_sub(by))..=(*range.end()).min(at.saturating_add(by))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<T> Plan<T> {
    /// Puts the next thing. Answers whether there may be more.
    fn go_on(
        &mut self,
        operation: &impl PlacementOperation<Things = T>,
        at: ChunkPos,
        old: &dyn OldWorld,
    ) -> bool {
        match self {
            Self::Open => *self = Self::Begun(operation.find(at, old), Placed::default()),
            Self::Begun(things, placed) => {
                if !operation.place(things, old, placed) {
                    *self = Self::Done(std::mem::take(placed));
                }
            }
            Self::Done(_) => return false,
        }
        true
    }
}

impl<O: PlacementOperation> Placement<O> {
    /// How many chunks around its own a thing can reach.
    fn chunks_reached(&self) -> i32 {
        i32::try_from(self.operation.spread().div_ceil(16)).unwrap_or(i32::MAX)
    }

    /// The place for the things of a chunk.
    fn start(&self, at: ChunkPos) -> Arc<Start<O::Things>> {
        let mut chunks = lock(&self.chunks);
        let start = chunks.entry(at).or_insert_with(|| {
            let [x, z] = chunks_of(&self.bounds());
            let by = self.chunks_reached();
            let readers = near(&x, at.x, by).count() * near(&z, at.z, by).count();
            Arc::new(Start {
                plan: Mutex::new(Plan::Open),
                readers: Mutex::new(u32::try_from(readers).unwrap_or(u32::MAX)),
            })
        });
        Arc::clone(start)
    }

    /// The chunks whose things can reach this one.
    fn starts_around(&self, at: ChunkPos) -> impl Iterator<Item = ChunkPos> {
        let [x, z] = chunks_of(&self.operation.bounds());
        let by = self.chunks_reached();
        let x = near(&x, at.x, by);
        near(&z, at.z, by).flat_map(move |z| x.clone().map(move |x| ChunkPos::new(x, z)))
    }

    fn use_start(
        &self,
        start: &Start<O::Things>,
        plan: &mut Plan<O::Things>,
        at: ChunkPos,
        old: &dyn OldWorld,
        each: impl FnOnce(&Placed),
    ) {
        while plan.go_on(&self.operation, at, old) {}
        if let Plan::Done(placed) = plan {
            each(placed);
        }
        let mut readers = lock(&start.readers);
        *readers = readers.saturating_sub(1);
        if *readers == 0 {
            lock(&self.chunks).remove(&at);
        }
    }
}

impl<O: PlacementOperation> ColumnOperation for Placement<O> {
    fn bounds(&self) -> BlockBox {
        self.operation.bounds().grown(self.operation.spread())
    }

    fn reach(&self) -> Reach {
        let (reach, starts) = (self.operation.reach(), self.operation.bounds());
        if starts.chunks().take(FEW_STARTS + 1).count() <= FEW_STARTS {
            let (min, max) = (starts.min().section(), starts.max().section());
            let chunks = BlockBox::new(min.bounds().min(), max.bounds().max());
            let around = Reach::area(chunks.grown(reach.blocks));
            return around.and(Reach { blocks: 0, ..reach });
        }
        // Asked from the chunk a thing reaches into, about the whole chunk it starts in.
        let away = self.chunks_reached().unsigned_abs().saturating_mul(16);
        reach.moved(away)
    }

    fn failure(&self) -> Option<&Failure> {
        self.operation.failure()
    }

    fn can_repeat(&self) -> bool {
        false
    }

    fn prepare(&self, at: ChunkPos, old: &dyn OldWorld) -> bool {
        self.starts_around(at)
            .any(|chunk| lock(&self.start(chunk).plan).go_on(&self.operation, chunk, old))
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let starts: Vec<_> = self
            .starts_around(at)
            .map(|chunk| (chunk, self.start(chunk)))
            .collect();
        // The blocks in this chunk, by the order of their starts.
        let mut found = vec![Placed::default(); starts.len()];
        let collect = |placed: &Placed, found: &mut Placed| {
            let here = |(block, _): &&(BlockPos, StateId)| block.section().chunk() == at;
            found.firm.extend(placed.firm.iter().filter(here));
            found.loose.extend(placed.loose.iter().filter(here));
        };
        // First those that no other worker is at, so that hardly anybody waits.
        let mut busy = Vec::new();
        for (number, (chunk, start)) in starts.iter().enumerate() {
            if let Ok(mut plan) = start.plan.try_lock() {
                self.use_start(start, &mut plan, *chunk, old, |placed| {
                    collect(placed, &mut found[number]);
                });
            } else {
                busy.push(number);
            }
        }
        for number in busy {
            let (chunk, start) = &starts[number];
            let mut plan = lock(&start.plan);
            self.use_start(start, &mut plan, *chunk, old, |placed| {
                collect(placed, &mut found[number]);
            });
        }
        let Some(lowest) = new.first().map(|section| section.y) else {
            return;
        };
        let loose = found.iter().flat_map(|placed| &placed.loose);
        let firm = found.iter().flat_map(|placed| &placed.firm);
        for &(block, state) in loose.chain(firm) {
            let height = usize::try_from(block.section().y - lowest).ok();
            if let Some(section) = height.and_then(|height| new.get_mut(height)) {
                section.blocks.set(block.index(), state);
            }
        }
    }
}

impl<O: PlacementOperation> Debug for Placement<O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Placement").field(&self.operation).finish()
    }
}
