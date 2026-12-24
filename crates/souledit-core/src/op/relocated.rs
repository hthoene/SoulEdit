//! Any operation, with a transform between what it computes and what is written.
//!
//! The changes go through stages, each of them a column operation of its own: what the operation computes,
//! then what each transform makes of it. A stage asks the one before for the chunks its changes come from,
//! which are kept for the chunks beside them. What does not fit is computed again.

use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use super::deform::{MOST_CHUNKS, SMALL, chunk_count};
use super::{
    BlockOperation, ColumnOperation, Operation, Reach, SearchOperation, SearchStep, empty_replaced,
    is_sparse,
};
use crate::common::biome::BiomeId;
use crate::common::buffers::Buffers;
use crate::common::pos::{BlockBox, BlockPos, ChunkPos, SECTION_BLOCKS};
use crate::common::section::{BlockSet, PackedContent, SectionContent};
use crate::common::shared::Failure;
use crate::common::state::StateId;
use crate::parse::MAX_DISTANCE;
use crate::pattern::choices::Pick;
use crate::transform::{Changes, Column, Step, Transform, TransformPlan};
use crate::world::{Later, OldWorld};

/// So many bytes of changes are kept between two stages of an edit: enough for a strip of some hundred
/// blocks that `#spread` reaches across.
const MOST_KEPT: usize = 32 << 20;

/// The changes would come from more chunks than an edit may read at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooScattered;

type Stage = Box<dyn ColumnOperation>;

/// The changes of some chunks, in the order of z and x.
type Columns = Vec<(ChunkPos, Arc<Column>)>;

impl Operation {
    /// The same operation with its changes placed as transforms say. Its own masks and patterns look at the
    /// places the changes come from. `heights` are those of the blocks of the world.
    pub fn relocated(
        self,
        plan: &TransformPlan,
        heights: &RangeInclusive<i32>,
    ) -> Result<Self, TooScattered> {
        let new = self.moved(plan, heights);
        let reach = new.reach();
        let around =
            (reach.blocks > MAX_DISTANCE.unsigned_abs()).then(|| new.bounds().grown(reach.blocks));
        let mut areas = reach.area.into_iter().chain(around);
        if areas.any(|area| chunk_count(&area) > MOST_CHUNKS) {
            return Err(TooScattered);
        }
        Ok(new)
    }

    pub(super) fn moved(self, plan: &TransformPlan, heights: &RangeInclusive<i32>) -> Self {
        // What lies outside of the world is never computed.
        let Some(bounds) = inside(&self.bounds(), heights) else {
            return self;
        };
        let operation = match self {
            Self::Search(operation) => {
                return Self::Search(Box::new(Searched {
                    operation,
                    plan: plan.clone(),
                    heights: heights.clone(),
                }));
            }
            Self::Block(operation) => Source::Sections(operation, Mutex::default()),
            Self::Column(operation) => Source::Columns(operation),
        };
        let first = Box::new(First { operation, bounds });
        Self::Column(Box::new(Landed(over(&plan.0, first))))
    }
}

/// The part of a box between the bottom and the top of the world.
fn inside(of: &BlockBox, heights: &RangeInclusive<i32>) -> Option<BlockBox> {
    let (min, max) = (of.min(), of.max());
    of.intersection(&BlockBox::new(
        BlockPos::new(min.x, *heights.start(), min.z),
        BlockPos::new(max.x, *heights.end(), max.z),
    ))
}

/// All sections that a box touches.
fn whole_sections(of: &BlockBox) -> BlockBox {
    let (min, max) = (of.min().section(), of.max().section());
    BlockBox::new(min.bounds().min(), max.bounds().max())
}

/// The stages that transforms add behind another one.
fn over(step: &Step, from: Stage) -> Stage {
    match step {
        Step::One(by) => Box::new(Relocated {
            bounds: by.target(&from.bounds()),
            from: Arc::new(Kept::new(from)),
            by: Arc::clone(by),
            begun: Mutex::default(),
        }),
        Step::All(steps) => steps.iter().fold(from, |from, step| over(step, from)),
        Step::Choice(pick, steps) => {
            let from = Arc::new(Kept::new(from));
            let way = |(number, step): (u16, &Step)| {
                let (from, pick) = (Arc::clone(&from), Arc::clone(pick));
                over(step, Box::new(Chosen { from, pick, number }))
            };
            Box::new(Joined((0..).zip(&**steps).map(way).collect()))
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether what was just computed is not complete, because another plugin still has to answer.
fn is_unfinished(old: &dyn OldWorld) -> bool {
    old.later().is_some_and(Later::is_asked)
}

/// Copies changes over others.
fn lay(changes: &SectionContent, new: &mut SectionContent) {
    let set = changes.blocks.blocks_where(|state| state != StateId::KEEP);
    new.blocks
        .fill_from(&set, &changes.blocks, |block| block, Some);
    new.block_entities
        .retain(|entity| !set.contains(entity.block));
    new.block_entities
        .extend_from_slice(&changes.block_entities);
    if let Some(biomes) = &changes.biomes {
        let set = biomes.blocks_where(|biome| biome != BiomeId::KEEP);
        new.biomes_mut()
            .fill_from(&set, biomes, |block| block, Some);
    }
}

/// The first stage: what the operation computes.
#[derive(Debug)]
struct First {
    operation: Source,
    bounds: BlockBox,
}

#[derive(Debug)]
enum Source {
    /// With the sections that are computed ahead, where jobs have to be short.
    Sections(
        Box<dyn BlockOperation>,
        Mutex<HashMap<ChunkPos, Vec<SectionContent>>>,
    ),
    Columns(Stage),
}

impl ColumnOperation for First {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        match &self.operation {
            Source::Sections(operation, _) => operation.chunks(),
            Source::Columns(operation) => operation.chunks(),
        }
    }

    fn reach(&self) -> Reach {
        match &self.operation {
            Source::Sections(operation, _) => operation.reach(),
            Source::Columns(operation) => operation.reach(),
        }
    }

    fn failure(&self) -> Option<&Failure> {
        match &self.operation {
            Source::Sections(operation, _) => operation.failure(),
            Source::Columns(operation) => operation.failure(),
        }
    }

    fn can_repeat(&self) -> bool {
        match &self.operation {
            Source::Sections(operation, _) => operation.can_repeat(),
            Source::Columns(operation) => operation.can_repeat(),
        }
    }

    fn prepare(&self, at: ChunkPos, old: &dyn OldWorld) -> bool {
        match &self.operation {
            Source::Sections(operation, ahead) => {
                let mut ahead = lock(ahead);
                let sections = ahead.entry(at).or_default();
                let mut heights = self.bounds.section_heights();
                let Some(y) = heights.nth(sections.len()) else {
                    return false;
                };
                let mut new = SectionContent::keep(y);
                operation.compute(at.section(y), old, &mut new);
                if !is_unfinished(old) {
                    sections.push(new);
                }
                true
            }
            Source::Columns(operation) => operation.prepare(at, old),
        }
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        match &self.operation {
            Source::Sections(operation, ahead) => {
                let mut ahead = lock(ahead).remove(&at).unwrap_or_default().into_iter();
                for new in new {
                    match ahead.next() {
                        Some(section) => *new = section,
                        None => operation.compute(at.section(new.y), old, new),
                    }
                }
            }
            Source::Columns(operation) => operation.compute(at, old, new),
        }
    }
}

/// What a stage has computed, for the chunks that need it next.
#[derive(Debug)]
struct Kept {
    stage: Stage,
    bounds: BlockBox,
    /// The chunks it may change, if it lists them.
    only: Option<HashSet<ChunkPos>>,
    in_order: bool,
    /// So many bytes are kept.
    most: usize,
    chunks: Mutex<Chunks>,
    buffers: Buffers<Vec<SectionContent>>,
}

#[derive(Debug, Default)]
struct Chunks {
    all: HashMap<ChunkPos, Slot>,
    bytes: usize,
    /// Counts the questions.
    now: u64,
}

/// The changes of a chunk, once somebody has computed them. Whoever needs them meanwhile waits.
type Cell = Arc<Mutex<Option<Arc<Column>>>>;

#[derive(Debug, Default)]
struct Slot {
    cell: Cell,
    /// 0 until it is computed.
    bytes: usize,
    /// The last question.
    used: u64,
}

impl Kept {
    fn new(stage: Stage) -> Self {
        Self {
            bounds: stage.bounds(),
            only: stage.chunks().map(|chunks| chunks.into_iter().collect()),
            in_order: stage.reach().in_order,
            most: MOST_KEPT,
            stage,
            chunks: Mutex::default(),
            buffers: Buffers::default(),
        }
    }

    fn may_change(&self, chunk: ChunkPos) -> bool {
        self.only.as_ref().is_none_or(|only| only.contains(&chunk))
    }

    fn cell(&self, at: ChunkPos) -> Cell {
        let mut chunks = lock(&self.chunks);
        chunks.now += 1;
        let now = chunks.now;
        let slot = chunks.all.entry(at).or_default();
        slot.used = now;
        Arc::clone(&slot.cell)
    }

    /// The changes of some chunks. First those that no other worker is at, so that hardly anybody waits.
    fn columns(&self, chunks: &[ChunkPos], old: &dyn OldWorld) -> Columns {
        let cells: Vec<_> = chunks.iter().map(|&chunk| self.cell(chunk)).collect();
        let mut found = vec![None; cells.len()];
        for (number, cell) in cells.iter().enumerate() {
            found[number] = match cell.try_lock() {
                Ok(mut column) => Some(self.open(&mut column, chunks[number], old)),
                Err(TryLockError::Poisoned(column)) => {
                    Some(self.open(&mut column.into_inner(), chunks[number], old))
                }
                Err(TryLockError::WouldBlock) => None,
            };
        }
        let all = chunks.iter().zip(&cells).zip(found);
        all.map(|((&chunk, cell), column)| {
            let column = column.unwrap_or_else(|| self.open(&mut lock(cell), chunk, old));
            (chunk, column)
        })
        .collect()
    }

    fn open(
        &self,
        cell: &mut Option<Arc<Column>>,
        at: ChunkPos,
        old: &dyn OldWorld,
    ) -> Arc<Column> {
        if let Some(column) = cell {
            return Arc::clone(column);
        }
        let heights = self.bounds.section_heights();
        let column: Column = self.buffers.lend(Vec::new, |new| {
            new.resize_with(heights.clone().count(), || SectionContent::keep(0));
            for (new, y) in new.iter_mut().zip(heights) {
                new.reset(y);
            }
            self.stage.compute(at, old, new);
            new.iter_mut().map(PackedContent::pack).collect()
        });
        let column = Arc::new(column);
        if !is_unfinished(old) {
            *cell = Some(Arc::clone(&column));
            self.note(at, &column);
        }
        column
    }

    /// Counts what a chunk takes and drops those that nobody has asked for the longest, if it is too much.
    fn note(&self, at: ChunkPos, column: &Column) {
        let bytes: usize = column.iter().map(PackedContent::bytes).sum();
        let bytes = bytes + size_of::<Slot>();
        let mut chunks = lock(&self.chunks);
        let chunks = &mut *chunks;
        let Some(slot) = chunks.all.get_mut(&at) else {
            return;
        };
        chunks.bytes += bytes - std::mem::replace(&mut slot.bytes, bytes).min(bytes);
        // With a memory of its own it would not give the same again.
        if chunks.bytes <= self.most || self.in_order {
            return;
        }
        let computed = chunks.all.iter().filter(|(_, slot)| slot.bytes > 0);
        let mut by_use: Vec<_> = computed.map(|(&at, slot)| (slot.used, at)).collect();
        by_use.sort_unstable_by_key(|&(used, _)| used);
        for (_, at) in by_use {
            if chunks.bytes <= self.most / 4 * 3 {
                break;
            }
            if let Some(slot) = chunks.all.remove(&at) {
                chunks.bytes = chunks.bytes.saturating_sub(slot.bytes);
            }
        }
    }

    /// Does a part of what computing a chunk takes; `false` if nothing is left but to ask for it.
    fn prepare(&self, at: ChunkPos, old: &dyn OldWorld) -> bool {
        let is_there = lock(&self.cell(at)).is_some();
        !is_there && self.stage.prepare(at, old)
    }
}

/// What a transform makes of the changes of the stage before.
#[derive(Debug)]
struct Relocated {
    from: Arc<Kept>,
    by: Arc<dyn Transform>,
    bounds: BlockBox,
    /// The first of the chunks that the changes of a chunk come from, where jobs have to be short.
    begun: Mutex<HashMap<ChunkPos, Columns>>,
}

impl Relocated {
    /// The chunks from which something lands in a chunk, in the order of z and x.
    fn sources(&self, at: ChunkPos) -> Vec<ChunkPos> {
        let from = &self.from;
        let parts = self.bounds.section_heights().filter_map(|y| {
            let source = self.by.source(&at.section(y).bounds());
            source.intersection(&from.bounds)
        });
        let chunks = parts.flat_map(|part| part.chunks());
        let mut chunks: Vec<_> = chunks.filter(|&chunk| from.may_change(chunk)).collect();
        chunks.sort_unstable_by_key(|chunk| (chunk.z, chunk.x));
        chunks.dedup();
        chunks
    }
}

impl ColumnOperation for Relocated {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let mut found = HashSet::new();
        for &chunk in self.from.only.as_ref()? {
            let heights = self.from.bounds.section_heights();
            let (low, high) = (
                chunk.section(*heights.start()),
                chunk.section(*heights.end()),
            );
            let column = BlockBox::new(low.bounds().min(), high.bounds().max());
            let Some(column) = column.intersection(&self.from.bounds) else {
                continue;
            };
            found.extend(self.by.target(&column).chunks());
            if !is_sparse(&self.bounds, found.len()) {
                return None;
            }
        }
        Some(found.into_iter().collect())
    }

    fn reach(&self) -> Reach {
        let (from, sources) = (self.from.stage.reach(), self.from.bounds);
        // A chunk is asked for as a whole, so the way counts in chunks and from their edges.
        let away = self.by.farthest(&whole_sections(&self.bounds)).div_ceil(16);
        let away = away.saturating_mul(16);
        let around = chunk_count(&self.bounds.grown(away));
        let is_near = away <= MAX_DISTANCE.unsigned_abs();
        let reach = if is_near && (chunk_count(&sources) > SMALL || around <= chunk_count(&sources))
        {
            from.moved(away)
        } else {
            let area = Reach::area(whole_sections(&sources).grown(from.blocks));
            area.and(Reach { blocks: 0, ..from })
        };
        reach.and(self.by.reach())
    }

    fn failure(&self) -> Option<&Failure> {
        self.from.stage.failure().or_else(|| self.by.failure())
    }

    fn can_repeat(&self) -> bool {
        self.from.stage.can_repeat()
    }

    fn prepare(&self, at: ChunkPos, old: &dyn OldWorld) -> bool {
        let sources = self.sources(at);
        let done = lock(&self.begun).get(&at).map_or(0, Vec::len);
        let Some(&next) = sources.get(done) else {
            let columns = lock(&self.begun).get(&at).cloned().unwrap_or_default();
            let first = *self.from.bounds.section_heights().start();
            let heights = self.bounds.section_heights();
            return self.by.prepare(at, &Changes::new(columns, first), heights);
        };
        if !self.from.prepare(next, old) {
            let mut column = self.from.columns(&[next], old);
            if !is_unfinished(old) {
                lock(&self.begun).entry(at).or_default().append(&mut column);
            }
        }
        true
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let mut columns = lock(&self.begun).remove(&at).unwrap_or_default();
        let sources = self.sources(at);
        columns.extend(self.from.columns(&sources[columns.len()..], old));
        let first = *self.from.bounds.section_heights().start();
        self.by.gather(at, &Changes::new(columns, first), old, new);
    }
}

/// The changes that a rule sends one of several ways.
#[derive(Debug)]
struct Chosen {
    from: Arc<Kept>,
    pick: Arc<dyn Pick>,
    number: u16,
}

impl ColumnOperation for Chosen {
    fn bounds(&self) -> BlockBox {
        self.from.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let only = self.from.only.as_ref()?;
        Some(only.iter().copied().collect())
    }

    fn reach(&self) -> Reach {
        self.from.stage.reach()
    }

    fn failure(&self) -> Option<&Failure> {
        self.from.stage.failure()
    }

    fn can_repeat(&self) -> bool {
        self.from.stage.can_repeat()
    }

    fn prepare(&self, at: ChunkPos, old: &dyn OldWorld) -> bool {
        self.from.prepare(at, old)
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let columns = self.from.columns(&[at], old);
        let changes = columns.iter().flat_map(|(_, column)| &***column);
        for (new, changes) in new.iter_mut().zip(changes) {
            if changes.is_keep() {
                continue;
            }
            changes.unpack_into(new);
            let mut picks = [0; SECTION_BLOCKS];
            self.pick
                .pick(at.section(new.y), &BlockSet::FULL, &mut picks);
            new.leave_out(&BlockSet::from_indices(&picks, |way| way != self.number));
        }
    }
}

/// Changes that went several ways.
#[derive(Debug)]
struct Joined(Vec<Stage>);

impl ColumnOperation for Joined {
    fn bounds(&self) -> BlockBox {
        let all = self.0.iter().map(|way| way.bounds());
        let nowhere = BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(0, 0, 0));
        all.reduce(|a, b| a.union(&b)).unwrap_or(nowhere)
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let mut found = HashSet::new();
        for way in &self.0 {
            found.extend(way.chunks()?);
        }
        is_sparse(&self.bounds(), found.len()).then(|| found.into_iter().collect())
    }

    fn reach(&self) -> Reach {
        let all = self.0.iter().map(|way| way.reach());
        all.fold(Reach::NONE, Reach::and)
    }

    fn failure(&self) -> Option<&Failure> {
        self.0.iter().find_map(|way| way.failure())
    }

    fn can_repeat(&self) -> bool {
        self.0.iter().all(|way| way.can_repeat())
    }

    fn prepare(&self, at: ChunkPos, old: &dyn OldWorld) -> bool {
        self.0.iter().any(|way| way.prepare(at, old))
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let mut buffers: Vec<_> = new
            .iter()
            .map(|section| SectionContent::keep(section.y))
            .collect();
        for way in &self.0 {
            // Sections that lie outside of what a way changes have none of its changes.
            let heights = way.bounds().section_heights();
            let is_part = |section: &SectionContent| heights.contains(&section.y);
            let Some(first) = buffers.iter().position(is_part) else {
                continue;
            };
            let count = buffers[first..].iter().take_while(|s| is_part(s)).count();
            let part = first..first + count;
            for buffer in &mut buffers[part.clone()] {
                buffer.reset(buffer.y);
            }
            way.compute(at, old, &mut buffers[part.clone()]);
            for (new, changes) in new[part.clone()].iter_mut().zip(&buffers[part]) {
                lay(changes, new);
            }
        }
    }
}

/// The last stage: the changes where they are written.
#[derive(Debug)]
struct Landed(Stage);

impl ColumnOperation for Landed {
    fn bounds(&self) -> BlockBox {
        self.0.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        self.0.chunks()
    }

    fn reach(&self) -> Reach {
        self.0.reach()
    }

    fn failure(&self) -> Option<&Failure> {
        self.0.failure()
    }

    fn can_repeat(&self) -> bool {
        self.0.can_repeat()
    }

    fn prepare(&self, at: ChunkPos, old: &dyn OldWorld) -> bool {
        self.0.prepare(at, old)
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        self.0.compute(at, old, new);
        for new in new {
            let blocks = &new.blocks;
            // Data alone was for the block at the place it comes from.
            new.block_entities
                .retain(|entity| blocks.get(entity.block) != StateId::KEEP);
            if let Some(old) = old.section(at.section(new.y)) {
                empty_replaced(old, new);
            }
        }
    }
}

/// The search looks at the world where it is; what it finds to do is moved.
#[derive(Debug)]
struct Searched {
    operation: Box<dyn SearchOperation>,
    plan: TransformPlan,
    heights: RangeInclusive<i32>,
}

impl SearchOperation for Searched {
    fn bounds(&self) -> BlockBox {
        let bounds = self.operation.bounds();
        let landing = inside(&bounds, &self.heights).map(|bounds| self.plan.target(&bounds));
        landing.map_or(bounds, |landing| bounds.union(&landing))
    }

    fn reach(&self) -> Reach {
        self.operation.reach()
    }

    fn holds_others(&self) -> bool {
        self.operation.holds_others()
    }

    fn waits_for_all(&self) -> bool {
        self.operation.waits_for_all()
    }

    fn failure(&self) -> Option<&Failure> {
        self.operation.failure()
    }

    fn bytes(&self) -> usize {
        self.operation.bytes()
    }

    fn step(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        match self.operation.step(chunks, old) {
            SearchStep::Go(next) => SearchStep::Go(next.moved(&self.plan, &self.heights)),
            step => step,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::op::Fill;
    use crate::sim::landscape;

    #[test]
    fn what_was_dropped_is_computed_again() {
        let (world, context) = landscape(5);
        let area = BlockBox::new(BlockPos::new(-20, 3, -20), BlockPos::new(35, 40, 35));
        let kept = |most| {
            let operation = Box::new(Fill {
                shape: Arc::new(area),
                mask: Some(crate::mask::parse("!air", &context).unwrap()),
                pattern: crate::pattern::parse("chest", &context).unwrap(),
                shared: Arc::clone(&context.shared),
            });
            let operation = Source::Sections(operation, Mutex::default());
            let mut kept = Kept::new(Box::new(First {
                operation,
                bounds: area,
            }));
            kept.most = most;
            kept
        };
        let (all, few) = (kept(usize::MAX), kept(20_000));
        let chunks: Vec<_> = area.chunks().collect();
        for _ in 0..2 {
            for near in chunks.windows(3) {
                let columns = [&all, &few].map(|kept| kept.columns(near, &world));
                for ((_, one), (_, two)) in columns[0].iter().zip(&columns[1]) {
                    for (one, two) in one.iter().zip(&**two) {
                        assert_eq!(one.unpack(0).blocks, two.unpack(0).blocks);
                    }
                }
            }
        }
        let count = |kept: &Kept| lock(&kept.chunks).all.len();
        assert_eq!(count(&all), chunks.len());
        assert!(count(&few) < chunks.len() / 2, "{}", count(&few));
        assert!(lock(&few.chunks).bytes <= 20_000);
    }
}
