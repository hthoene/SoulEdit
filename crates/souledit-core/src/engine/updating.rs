//! The updates of the game for the blocks of an edit: noted when they are written, run once all of
//! them are there.
//!
//! First every block and the six around it take their shape from their neighbours, in all chunks of
//! the edit, then every block tells its neighbours. So no block sees one that the edit still has to
//! replace.

use std::collections::{HashMap, VecDeque};
use std::ops::{Range, RangeInclusive};
use std::sync::Arc;

use super::compute::{Column, guarded};
use super::memory::{Memory, Permit};
use super::plan::ChunkArea;
use super::waiting::Shelf;
use super::{Allowed, Failure, RecordError};
use crate::common::pos::{ChunkPos, SectionPos};
use crate::common::section::BlockSet;
use crate::common::shape::Shape;
use crate::common::state::{Direction, StateId};
use crate::op::Unsettled;
use crate::world::{MAX_UPDATED, UpdateKind};

/// Chunks whose blocks are fetched ahead.
const MOST_FETCHED: usize = 64;
/// So many blocks get their updates at once even if there is no time.
const LEAST_AT_ONCE: u32 = 256;

/// Which blocks of an edit get the updates of the game.
#[derive(Clone, Debug)]
pub enum Updates {
    /// Those it changes.
    Changed,
    /// All of a shape in the chunks the edit goes through, whether it changes them or not. Its limit
    /// counts for them too.
    Within(Arc<dyn Shape>),
    /// These, as far as the edit changes them or a block beside them. They take their shape and
    /// begin to flow or fall, and tell nobody, as in a chunk that was just generated. What cannot
    /// stay breaks without leaving items.
    Unsettled(Arc<Unsettled>),
    /// None. The light of the chunks in which the shape has blocks is computed anew instead. The
    /// edit then neither reads nor writes blocks, and what may not be changed does not matter.
    Light(Arc<dyn Shape>),
}

/// Blocks of a chunk by the heights of their sections, the lowest one first.
pub(super) type Marks = Vec<(i32, BlockSet)>;

/// The same for a chunk and those beside it, none of them empty.
pub(super) type Around = VecDeque<(ChunkPos, Marks)>;

/// What is left to do for the updates of an edit.
#[derive(Debug)]
pub(super) struct UpdateWork {
    what: Updates,
    limit: u64,
    memory: Arc<Memory>,
    /// Where marks go if there are too many.
    shelf: Arc<Shelf>,
    phase: Phase,
    /// Blocks that got both kinds of updates, or chunks whose light is computed anew.
    pub updated: u64,
    /// What updating a block takes, in picoseconds.
    block_ps: u64,
}

#[derive(Debug)]
enum Phase {
    /// The edit still writes.
    Noting(Vec<Marked>),
    Running(Pass),
    /// Asks for light instead: the number of the chunk in the plan whose turn it is, and how many
    /// there are.
    Lighting(u64, u64),
    Over,
}

/// Goes through all chunks for one kind of update.
#[derive(Debug)]
struct Pass {
    kind: UpdateKind,
    /// In the order of the plan.
    marked: Arc<[Marked]>,
    /// The chunk whose turn it is.
    at: usize,
    /// The marks of this chunk and those behind it, `None` while a job fetches them.
    fetched: VecDeque<Option<Fetched>>,
}

/// The marks of a chunk, packed.
#[derive(Debug)]
pub(super) struct Marked {
    number: u64,
    chunk: ChunkPos,
    /// So many of them get updates, the first ones.
    count: u32,
    form: Form,
    _permit: Permit,
}

#[derive(Debug)]
enum Form {
    Memory(Box<[u8]>),
    /// From where to where in the file.
    Disk(u64, u64),
}

#[derive(Debug)]
struct Fetched {
    marks: Around,
    _permit: Permit,
}

/// The job that notes which blocks of a chunk get updates.
#[derive(Debug)]
pub(super) struct Noting {
    pub what: Updates,
    /// The chunk as it was written.
    pub column: Column,
    /// The sections the edit may change, and those of the world.
    pub heights: RangeInclusive<i32>,
    pub world: RangeInclusive<i32>,
    pub allowed: Option<Arc<dyn Allowed>>,
    pub memory: Arc<Memory>,
    pub shelf: Arc<Shelf>,
    /// `None` if there are none.
    pub marked: Result<Option<Marked>, Failure>,
    /// Blocks that get none because of what may not be changed.
    pub left_out: u64,
}

/// The job that fetches the marks of a chunk.
#[derive(Debug)]
pub(super) struct Fetching {
    /// Of the blocks beside, only these count.
    only: Option<Arc<Unsettled>>,
    kind: UpdateKind,
    place: usize,
    marked: Arc<[Marked]>,
    /// The sections of the world.
    world: RangeInclusive<i32>,
    allowed: Option<Arc<dyn Allowed>>,
    memory: Arc<Memory>,
    shelf: Arc<Shelf>,
    fetched: Option<Result<Fetched, Failure>>,
}

impl UpdateWork {
    pub fn new(what: Updates, memory: &Arc<Memory>, limit: Option<u64>) -> Self {
        Self {
            limit: match what {
                // Counted already.
                Updates::Changed | Updates::Unsettled(_) | Updates::Light(_) => u64::MAX,
                Updates::Within(_) => limit.unwrap_or(u64::MAX),
            },
            what,
            memory: Arc::clone(memory),
            shelf: Arc::new(Shelf::new(Arc::clone(memory))),
            phase: Phase::Noting(Vec::new()),
            updated: 0,
            block_ps: 1_000_000,
        }
    }

    /// Begins at once with the light of so many chunks, if that is what it is for.
    pub fn begin_light(&mut self, chunks: u64) -> bool {
        let is_light = matches!(self.what, Updates::Light(_));
        if is_light {
            self.phase = Phase::Lighting(0, chunks);
            self.skip_light(0);
        }
        is_light
    }

    /// The numbers of the chunks whose light is still to be asked for.
    pub const fn light(&self) -> Option<Range<u64>> {
        match self.phase {
            Phase::Lighting(at, all) => Some(at..all),
            _ => None,
        }
    }

    /// Whether the light of a chunk is meant.
    pub fn lights(&self, chunk: ChunkPos) -> bool {
        let Updates::Light(shape) = &self.what else {
            return false;
        };
        let mut heights = shape.bounds().section_heights();
        heights.any(|y| !shape.blocks_in(chunk.section(y)).is_empty())
    }

    /// Goes on to the chunk so many places behind.
    pub fn skip_light(&mut self, by: u64) {
        if let Phase::Lighting(at, all) = &mut self.phase {
            *at += by;
            if at >= all {
                self.phase = Phase::Over;
            }
        }
    }

    /// Whether something may have to be noted for a chunk that is written.
    pub fn wants(&self, column: &Column) -> bool {
        let is_unchanged = !matches!(self.what, Updates::Within(_)) && column.written == 0;
        self.is_noting() && !is_unchanged
    }

    /// The job for that.
    pub fn note(
        &self,
        column: Column,
        [heights, world]: [&RangeInclusive<i32>; 2],
        allowed: Option<&Arc<dyn Allowed>>,
    ) -> Noting {
        Noting {
            what: self.what.clone(),
            column,
            heights: heights.clone(),
            world: world.clone(),
            allowed: allowed.cloned(),
            memory: Arc::clone(&self.memory),
            shelf: Arc::clone(&self.shelf),
            marked: Ok(None),
            left_out: 0,
        }
    }

    pub fn noted(&mut self, marked: Marked) {
        if let Phase::Noting(all) = &mut self.phase {
            all.push(marked);
        }
    }

    pub const fn is_noting(&self) -> bool {
        matches!(self.phase, Phase::Noting(_))
    }

    pub const fn is_over(&self) -> bool {
        matches!(self.phase, Phase::Over)
    }

    /// Every chunk is written and noted. Answers whether the limit cuts some blocks off.
    pub fn begin(&mut self) -> bool {
        let Phase::Noting(all) = &mut self.phase else {
            return false;
        };
        // The jobs came back in any order.
        all.sort_unstable_by_key(|marked| marked.number);
        let mut left = self.limit;
        let mut is_cut = false;
        for marked in &mut *all {
            let most = u32::try_from(left).unwrap_or(u32::MAX);
            is_cut |= marked.count > most;
            marked.count = marked.count.min(most);
            left -= u64::from(marked.count);
        }
        all.retain(|marked| marked.count > 0);
        let marked = std::mem::take(all).into();
        let kind = if matches!(self.what, Updates::Unsettled(_)) {
            UpdateKind::ShapesWithoutDrops
        } else {
            UpdateKind::Shapes
        };
        self.phase = Pass::begin(kind, marked);
        is_cut
    }

    /// No more updates; those that have run stay.
    pub fn end(&mut self) {
        self.phase = Phase::Over;
    }

    /// The next job that fetches marks, if it is time for one.
    pub fn fetch(
        &mut self,
        world: &RangeInclusive<i32>,
        allowed: Option<&Arc<dyn Allowed>>,
    ) -> Option<Fetching> {
        let Phase::Running(pass) = &mut self.phase else {
            return None;
        };
        let place = pass.at + pass.fetched.len();
        if pass.fetched.len() >= MOST_FETCHED || place >= pass.marked.len() {
            return None;
        }
        pass.fetched.push_back(None);
        Some(Fetching {
            only: match &self.what {
                Updates::Unsettled(unsettled) => Some(Arc::clone(unsettled)),
                _ => None,
            },
            kind: pass.kind,
            place,
            marked: Arc::clone(&pass.marked),
            world: world.clone(),
            allowed: allowed.cloned(),
            memory: Arc::clone(&self.memory),
            shelf: Arc::clone(&self.shelf),
            fetched: None,
        })
    }

    /// Takes a job back.
    pub fn fetched(&mut self, fetching: Fetching) -> Result<(), Failure> {
        // The updates may have ended meanwhile.
        if let Phase::Running(pass) = &mut self.phase
            && pass.kind == fetching.kind
            && let Some(fetched) = fetching.fetched
            && let Some(place) = fetching.place.checked_sub(pass.at)
            && let Some(place) = pass.fetched.get_mut(place)
        {
            *place = Some(fetched?);
        }
        Ok(())
    }

    /// The chunk whose turn it is, once its marks are there.
    pub fn next(&self) -> Option<ChunkPos> {
        let Phase::Running(pass) = &self.phase else {
            return None;
        };
        pass.fetched.front()?.as_ref()?;
        Some(pass.marked.get(pass.at)?.chunk)
    }

    /// The marks that are left of that chunk and those beside it.
    pub fn marks(&mut self) -> Option<&mut Around> {
        match &mut self.phase {
            Phase::Running(pass) => Some(&mut pass.fetched.front_mut()?.as_mut()?.marks),
            _ => None,
        }
    }

    /// The chunks that have to be loaded next, each with those around it; `None` before all blocks
    /// are written.
    pub fn next_chunks(&self) -> Option<Box<dyn Iterator<Item = ChunkPos> + '_>> {
        let Phase::Running(pass) = &self.phase else {
            return None;
        };
        let around = |marked: &Marked| ChunkArea::around(marked.chunk, 1).iter();
        Some(Box::new(pass.marked.iter().skip(pass.at).flat_map(around)))
    }

    /// The next blocks and their chunk, as many as get their updates in this time.
    pub fn batch(&self, left_ns: u64) -> Option<(UpdateKind, ChunkPos, Marks)> {
        let Phase::Running(pass) = &self.phase else {
            return None;
        };
        let Some((chunk, marks)) = pass.fetched.front()?.as_ref()?.marks.front() else {
            return Some((pass.kind, pass.marked.get(pass.at)?.chunk, Marks::new()));
        };
        let in_time = left_ns.saturating_mul(1_000) / self.block_ps;
        let most = in_time.clamp(LEAST_AT_ONCE.into(), MAX_UPDATED.into());
        let batch = first(marks, u32::try_from(most).unwrap_or(MAX_UPDATED));
        Some((pass.kind, *chunk, batch))
    }

    /// These blocks have got their updates in this time.
    pub fn done(&mut self, batch: &Marks, took_ns: u64) {
        let count = count(batch);
        if count > 0 {
            // What they set off differs much, so it counts soon.
            let sample = took_ns.saturating_mul(1_000) / u64::from(count);
            let sample = sample.min(self.block_ps * 8);
            self.block_ps = ((self.block_ps * 3 + sample) / 4).max(1_000);
        }
        let Phase::Running(pass) = &mut self.phase else {
            return;
        };
        if pass.kind == UpdateKind::Neighbors {
            self.updated += u64::from(count);
        }
        let Some(Some(front)) = pass.fetched.front_mut() else {
            return;
        };
        if let Some((_, marks)) = front.marks.front_mut() {
            for ((_, marks), (_, done)) in marks.iter_mut().zip(batch) {
                marks.subtract(done);
            }
            marks.retain(|(_, marks)| !marks.is_empty());
            if marks.is_empty() {
                front.marks.pop_front();
            }
        }
        if !front.marks.is_empty() {
            return;
        }
        pass.fetched.pop_front();
        pass.at += 1;
        if pass.at < pass.marked.len() {
            return;
        }
        self.phase = match pass.kind {
            UpdateKind::Shapes => Pass::begin(UpdateKind::Neighbors, Arc::clone(&pass.marked)),
            UpdateKind::ShapesWithoutDrops | UpdateKind::Neighbors => Phase::Over,
        };
    }

    /// Chunks done and all of them, once the updates run.
    pub fn progress(&self) -> Option<(u64, u64)> {
        if let Phase::Lighting(at, all) = self.phase {
            return Some((at, all));
        }
        let Phase::Running(pass) = &self.phase else {
            return None;
        };
        let before = match pass.kind {
            UpdateKind::Shapes | UpdateKind::ShapesWithoutDrops => 0,
            UpdateKind::Neighbors => pass.marked.len(),
        };
        Some(((before + pass.at) as u64, 2 * pass.marked.len() as u64))
    }
}

impl Pass {
    /// Over at once if there is nothing to do.
    fn begin(kind: UpdateKind, marked: Arc<[Marked]>) -> Phase {
        if marked.is_empty() {
            return Phase::Over;
        }
        Phase::Running(Self {
            kind,
            marked,
            at: 0,
            fetched: VecDeque::new(),
        })
    }
}

impl Noting {
    pub fn run(mut self) -> Self {
        self.marked = match guarded(|| self.marks()) {
            Ok((marks, left_out)) => {
                self.left_out = left_out;
                self.pack(&marks).map_err(Failure::Record)
            }
            Err(failure) => Err(failure),
        };
        self
    }

    /// The blocks that get updates, and how many others would if everything might be changed.
    fn marks(&self) -> (Marks, u64) {
        let mut marks: Marks = match &self.what {
            Updates::Changed | Updates::Unsettled(_) => {
                let written = &self.column.sections[..self.column.written];
                let changed = written.iter().map(|new| {
                    let mut marks = new.blocks.blocks_where(|state| state != StateId::KEEP);
                    // A comparator also reads the contents.
                    for entity in &new.block_entities {
                        marks.insert(entity.block);
                    }
                    (new.y, marks)
                });
                changed.collect()
            }
            Updates::Light(_) => Marks::new(),
            Updates::Within(shape) => {
                let blocks = |y| (y, shape.blocks_in(self.column.chunk.section(y)));
                self.heights.clone().map(blocks).collect()
            }
        };
        if let Updates::Unsettled(unsettled) = &self.what {
            for (y, marks) in &mut marks {
                let at = self.column.chunk.section(*y);
                let (inside, mut near) = (unsettled.blocks_in(at), BlockSet::EMPTY);
                unite_beside(at, &inside, &mut near, |at| Some(unsettled.blocks_in(at)));
                near.unite(&inside);
                marks.intersect(&near);
            }
        }
        marks.retain(|(_, marks)| !marks.is_empty());
        marks.sort_unstable_by_key(|&(y, _)| y);
        let left_out = self.allowed.as_deref().map_or(0, |allowed| {
            leave_out(allowed, self.column.chunk, &self.world, &mut marks)
        });
        (marks, left_out)
    }

    fn pack(&self, marks: &Marks) -> Result<Option<Marked>, RecordError> {
        if marks.is_empty() {
            return Ok(None);
        }
        let bytes = write(marks);
        let own = size_of::<Marked>();
        let (form, permit) = if let Some(permit) = self.memory.take_to_wait(own + bytes.len()) {
            (Form::Memory(bytes.into()), permit)
        } else {
            let from = self.shelf.append(&bytes)?;
            let to = from + bytes.len() as u64;
            (Form::Disk(from, to), self.memory.take(own))
        };
        Ok(Some(Marked {
            number: self.column.number,
            chunk: self.column.chunk,
            count: count(marks),
            form,
            _permit: permit,
        }))
    }
}

impl Fetching {
    pub fn run(mut self) -> Self {
        self.fetched = Some(self.fetch().map_err(Failure::Record));
        self
    }

    fn fetch(&self) -> Result<Fetched, RecordError> {
        let damaged = || RecordError::Failed("noted blocks came back damaged".to_owned());
        let marked = self.marked.get(self.place).ok_or_else(damaged)?;
        let marks = match &marked.form {
            Form::Memory(bytes) => read(bytes),
            &Form::Disk(from, to) => read(&self.shelf.read(from, to)?),
        };
        let marks = first(&marks.ok_or_else(damaged)?, marked.count);
        let marks = match self.kind {
            UpdateKind::Shapes | UpdateKind::ShapesWithoutDrops => {
                self.with_those_around(marked.chunk, &marks)
            }
            UpdateKind::Neighbors => Around::from([(marked.chunk, marks)]),
        };
        let bytes = marks.iter().map(|(_, marks)| size_of_val(&**marks)).sum();
        Ok(Fetched {
            _permit: self.memory.take(bytes),
            marks,
        })
    }

    /// The blocks and the six around each: what lost its hold or got something to connect to lies
    /// beside a changed block, and only a marked one takes a new shape. Those that touch a protected
    /// block are left out.
    fn with_those_around(&self, chunk: ChunkPos, marks: &Marks) -> Around {
        let mut chunks = Around::from([(chunk, Marks::new())]);
        for (at, blocks) in touched(chunk, &self.world, marks) {
            let place = chunks.iter().position(|(chunk, _)| *chunk == at.chunk());
            match place.and_then(|place| chunks.get_mut(place)) {
                Some((_, marks)) => marks.push((at.y, blocks)),
                None => chunks.push_back((at.chunk(), vec![(at.y, blocks)])),
            }
        }
        // The map has them in any order.
        chunks.make_contiguous()[1..].sort_unstable_by_key(|(chunk, _)| (chunk.z, chunk.x));
        for (chunk, marks) in &mut chunks {
            if let Some(only) = &self.only {
                for (y, marks) in &mut *marks {
                    marks.intersect(&only.blocks_in(chunk.section(*y)));
                }
                marks.retain(|(_, marks)| !marks.is_empty());
            }
            marks.sort_unstable_by_key(|&(y, _)| y);
            if let Some(allowed) = self.allowed.as_deref() {
                leave_out(allowed, *chunk, &self.world, marks);
            }
        }
        chunks.retain(|(_, marks)| !marks.is_empty());
        chunks
    }
}

fn count(marks: &Marks) -> u32 {
    marks.iter().map(|(_, marks)| marks.count()).sum()
}

/// The first `most` blocks.
fn first(marks: &Marks, most: u32) -> Marks {
    let mut left = most;
    let mut first = Marks::new();
    for (y, marks) in marks {
        if left == 0 {
            break;
        }
        let marks = marks.first(left);
        left -= marks.count();
        first.push((*y, marks));
    }
    first
}

const fn beside(at: SectionPos, to: Direction) -> SectionPos {
    let [x, y, z] = to.offset();
    SectionPos::new(at.x + x, at.y + y, at.z + z)
}

/// The blocks and the six around each, as far as the world reaches.
fn touched(
    chunk: ChunkPos,
    world: &RangeInclusive<i32>,
    marks: &Marks,
) -> HashMap<SectionPos, BlockSet> {
    let mut touched = HashMap::new();
    for (y, marks) in marks {
        let at = chunk.section(*y);
        let mut add = |at: SectionPos, blocks: &BlockSet| {
            if !blocks.is_empty() && world.contains(&at.y) {
                touched.entry(at).or_insert(BlockSet::EMPTY).unite(blocks);
            }
        };
        add(at, marks);
        for to in Direction::ALL {
            add(at, &marks.stepped(to));
            add(beside(at, to), &marks.leaving(to));
        }
    }
    touched
}

/// Adds the six blocks around each of the `inside` of a section, and around those of the sections
/// beside it, as far as they lie in it.
fn unite_beside(
    at: SectionPos,
    inside: &BlockSet,
    near: &mut BlockSet,
    others: impl Fn(SectionPos) -> Option<BlockSet>,
) {
    for to in Direction::ALL {
        near.unite(&inside.stepped(to));
        // What steps in from the section on the other side.
        if let Some(other) = others(beside(at, to.opposite())) {
            near.unite(&other.leaving(to));
        }
    }
}

/// Takes out what may not be changed and what lies beside it, since an update of a block may change
/// those around it. Answers how many blocks that are.
fn leave_out(
    allowed: &dyn Allowed,
    chunk: ChunkPos,
    world: &RangeInclusive<i32>,
    marks: &mut Marks,
) -> u64 {
    let mut denied = touched(chunk, world, marks);
    denied.retain(|&at, blocks| {
        let mut kept = blocks.clone();
        allowed.retain(at, &mut kept);
        blocks.subtract(&kept);
        !blocks.is_empty()
    });
    if denied.is_empty() {
        return 0;
    }
    let mut left_out = 0;
    for (y, marks) in &mut *marks {
        let at = chunk.section(*y);
        let inside = denied.get(&at).cloned().unwrap_or(BlockSet::EMPTY);
        let mut near = inside.clone();
        unite_beside(at, &inside, &mut near, |at| denied.get(&at).cloned());
        let before = marks.count();
        marks.subtract(&near);
        left_out += u64::from(before - marks.count());
    }
    marks.retain(|(_, marks)| !marks.is_empty());
    left_out
}

/// Each section as its height, which of its words differ from the one before, and those words. So a
/// box takes 20 bytes and only a random mix all 512.
fn write(marks: &Marks) -> Vec<u8> {
    let mut out = Vec::new();
    for (y, marks) in marks {
        out.extend(y.to_le_bytes());
        let mut before = 0;
        let mut differing = 0_u64;
        for (place, &word) in marks.words().iter().enumerate() {
            differing |= u64::from(word != before) << place;
            before = word;
        }
        out.extend(differing.to_le_bytes());
        for (place, word) in marks.words().iter().enumerate() {
            if differing >> place & 1 == 1 {
                out.extend(word.to_le_bytes());
            }
        }
    }
    out
}

/// What [`write`] has written, `None` if it was something else.
fn read(mut bytes: &[u8]) -> Option<Marks> {
    let mut marks = Marks::new();
    while let Some((y, rest)) = bytes.split_first_chunk() {
        let (differing, mut rest) = rest.split_first_chunk()?;
        let differing = u64::from_le_bytes(*differing);
        let mut word = 0;
        let mut words = [0; 64];
        for (place, into) in words.iter_mut().enumerate() {
            if differing >> place & 1 == 1 {
                let (next, behind) = rest.split_first_chunk()?;
                word = u64::from_le_bytes(*next);
                rest = behind;
            }
            *into = word;
        }
        marks.push((i32::from_le_bytes(*y), BlockSet::from_words(words)));
        bytes = rest;
    }
    bytes.is_empty().then_some(marks)
}
