//! The jobs that run in the background, and what they report.

use std::collections::VecDeque;
use std::ops::RangeInclusive;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::allowed::{Forbidden, Refused, leave_out};
use super::budget::units;
use super::entities::EntityJob;
use super::memory::{Memory, Permit};
use super::paying::{Bill, Items, Share, Terms};
use super::searching::Search;
use super::updating::{Fetching, Noting};
use super::view::{OldColumn, View, ViewCache};
use super::waiting::{Packed, Shelf};
use super::{Allowed, Change, EditId, End, Failure, Piece, Recorder, Summary, Urgency};
use crate::common::biome::BiomeId;
use crate::common::pos::{BlockIndex, ChunkPos, SECTION_BLOCKS, SectionPos};
use crate::common::section::{BlockSet, Section, SectionContent};
use crate::common::state::StateId;
use crate::op::Operation;
use crate::world::{Later, OldWorld};

/// A job in pieces, so that others get their turn between them where a job holds them up.
pub(super) trait Job: Send + 'static {
    /// Does the next piece. `last_ns` is the time the one before took, 0 if nobody counts. Answers
    /// whether there are more.
    fn go_on(&mut self, piece: Piece, last_ns: u64) -> bool;

    /// What came of it, once there are no more.
    fn done(self) -> Content;
}

/// What a job tells the engine.
#[derive(Debug)]
pub(super) struct Report {
    pub edit: EditId,
    pub content: Content,
}

#[derive(Debug)]
pub(super) enum Content {
    Searched(Box<Search>),
    Computed(Box<Computed>),
    /// The work on a chunk has to go on later.
    PutOff(Box<Compute>),
    Packed(Box<Packing>),
    Recorded(Box<Record>),
    /// These items were taken for the chunks that wait for them.
    Paid(Items),
    /// What could not be paid is left out.
    Shared(Box<Share>),
    Entities(Box<EntityJob>, Result<(), Failure>),
    /// The blocks of a written chunk are noted for their updates.
    Noted(Box<Noting>),
    /// They are there again.
    Fetched(Box<Fetching>),
    Closed(Summary),
}

/// Packs an old chunk that has to wait.
#[derive(Debug)]
pub(super) struct Packing {
    pub waits: Waits,
    pub open: Arc<OldColumn>,
    /// For the packed form, so that it fits in beside the other one.
    pub reserve: Option<Permit>,
    /// `None` until the job has run.
    pub packed: Option<Result<OldColumn, Failure>>,
}

/// Where an old chunk waits.
#[derive(Clone, Copy, Debug)]
pub(super) enum Waits {
    /// Under this number in the area that is read as a whole.
    Area(usize),
    /// Among those around the chunks to be computed.
    Window(ChunkPos),
}

/// The blocks of a section of which each may take long are computed in rows at first, then as many
/// at once as are done in this time.
const PART_NS: RangeInclusive<u64> = 250_000..=2_000_000;
const ROW: usize = 16;

/// Computes the new sections of a chunk, one after another.
#[derive(Debug)]
pub(super) struct Compute {
    pub number: u64,
    pub chunk: ChunkPos,
    pub operation: Arc<Operation>,
    pub allowed: Option<Arc<dyn Allowed>>,
    pub forbidden: Option<Arc<Forbidden>>,
    pub terms: Option<Arc<Terms>>,
    pub cancelled: Arc<AtomicBool>,
    pub view: View,
    /// One "keep" section for each height the edit may change.
    pub new: Vec<SectionContent>,
    pub permit: Permit,
    pub at: Place,
    pub urgency: Urgency,
    /// Why it has to go on later, until it does.
    pub put_off: Option<Box<Failure>>,
    /// Where it is put off again and again, and since when.
    pub since: Option<Box<(Standstill, u64)>>,
    /// The result, once there is one.
    pub computed: Option<Result<Column, Failure>>,
    /// The buffers that hold nothing any more.
    pub spare: Vec<SectionContent>,
}

/// As long as this stays the same, neither the chunk nor its edit gets on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Standstill {
    section: usize,
    blocks: usize,
    /// What other plugins have answered for the piece that comes next.
    answers: usize,
    /// How many chunks of the edit are computed.
    chunks: u64,
}

/// How far the computing of a chunk is.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    section: usize,
    /// The blocks of the section that are done, and how many come next.
    blocks: usize,
    next: usize,
}

/// The chunks of an edit that have to be computed one after another. Each of them has its job, but
/// a job takes the chunk whose turn it is, and one that comes while another is at work leaves its
/// share to that one. So no worker ever waits.
#[derive(Debug, Default)]
pub(super) struct Queue(Mutex<Turns>);

#[derive(Debug, Default)]
struct Turns {
    waiting: VecDeque<Compute>,
    /// Jobs that have come and whose chunk is not computed yet.
    due: usize,
    busy: bool,
}

#[derive(Debug)]
pub(super) struct Computed {
    pub number: u64,
    /// `Err` if the operation failed or panicked, or something before it did.
    pub column: Result<Column, Failure>,
    /// The buffers that hold nothing any more.
    pub spare: Vec<SectionContent>,
    pub view: View,
}

/// The new sections of a chunk on their way into the world.
#[derive(Debug)]
pub(super) struct Column {
    pub number: u64,
    pub chunk: ChunkPos,
    /// Only sections in which something changes, the lowest one first until some are
    /// [brought forward](Self::bring_forward).
    pub sections: Vec<SectionContent>,
    /// For each of them the blocks that change.
    pub changed: Vec<u32>,
    /// Positions that would have changed but may not.
    pub left_out: u32,
    /// Blocks that it may not place, and how many it has left out.
    pub forbidden: Refused,
    /// So many of them are written.
    pub written: usize,
    /// What they replace, for the recorder.
    pub old: Option<Arc<OldColumn>>,
    /// Old sections in place of those in `old`: something else has changed them after they were
    /// read, or the chunk was packed.
    pub corrected: Vec<SectionContent>,
    /// How often that happened.
    pub corrections: u8,
    /// Only if the edit pays.
    pub dues: Option<Box<Dues>>,
    pub permit: Option<Permit>,
}

/// Hands old content to the recorder.
#[derive(Debug)]
pub(super) struct Record {
    pub recorder: Box<dyn Recorder>,
    pub corrections: Vec<Correction>,
    pub columns: Vec<Column>,
    pub flush: bool,
    /// How many of the corrections and then of the columns are recorded.
    pub recorded: usize,
    pub result: Result<(), Failure>,
}

/// The true old content of recorded sections.
#[derive(Debug)]
pub(super) struct Correction {
    pub chunk: ChunkPos,
    pub old: Vec<SectionContent>,
    /// The chunk, if it waits for the correction before it is written.
    pub column: Option<Column>,
}

/// Runs code that is not the engine's. Its data is only thrown away after a panic.
pub(super) fn guarded<T>(work: impl FnOnce() -> T) -> Result<T, Failure> {
    catch_unwind(AssertUnwindSafe(work)).map_err(|_| Failure::Panicked)
}

impl Queue {
    fn turns(&self) -> MutexGuard<'_, Turns> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds the next chunk. A job that calls [`run`](Self::run) has to follow.
    pub fn push(&self, compute: Compute) {
        self.turns().waiting.push_back(compute);
    }

    /// Whether the job of one chunk, which begins now, has to go on with [`next`](Self::next).
    /// Otherwise another one does its share.
    pub fn begin(&self) -> bool {
        let mut turns = self.turns();
        turns.due += 1;
        !std::mem::replace(&mut turns.busy, true)
    }

    /// The next chunk for the job at work, `None` if it is over.
    pub fn next(&self) -> Option<Compute> {
        let mut turns = self.turns();
        let next = (turns.due > 0).then(|| turns.waiting.pop_front()).flatten();
        if next.is_some() {
            turns.due -= 1;
        } else {
            turns.busy = false;
        }
        next
    }
}

impl Packing {
    pub fn run(mut self, memory: &Arc<Memory>, shelf: &Arc<Shelf>) -> Self {
        self.reserve = None;
        let packed = guarded(|| Packed::new(&self.open.sections, memory, shelf));
        self.packed = Some(match packed {
            Ok(Ok((packed, permit))) => Ok(OldColumn {
                sections: Vec::new(),
                packed: Some(packed),
                light: self.open.light.clone(),
                _permit: permit,
            }),
            Ok(Err(error)) => Err(Failure::Record(error)),
            Err(failure) => Err(failure),
        });
        self
    }
}

impl Place {
    /// The first piece is a single row.
    pub const START: Self = Self {
        section: 0,
        blocks: 0,
        next: 0,
    };
}

impl Compute {
    /// Computes the next section or a part of it. Answers whether that was the last one.
    fn compute(&mut self, piece: Piece, last_ns: u64) -> bool {
        let Self {
            chunk,
            operation,
            view,
            new,
            at,
            ..
        } = self;
        match &**operation {
            Operation::Block(operation) => {
                let Some(section) = new.get_mut(at.section) else {
                    return true;
                };
                let place = chunk.section(section.y);
                if piece == Piece::Section && operation.has_parts() {
                    if last_ns < *PART_NS.start() {
                        at.next = (at.next * 4).min(SECTION_BLOCKS);
                    } else if last_ns > *PART_NS.end() {
                        at.next /= 4;
                    }
                    at.next = at.next.max(ROW);
                    let end = (at.blocks + at.next).min(SECTION_BLOCKS);
                    let part = BlockSet::from_rows(at.blocks..end);
                    operation.compute_part(place, view, &part, section);
                    if end < SECTION_BLOCKS {
                        at.blocks = end;
                        return false;
                    }
                    at.blocks = 0;
                } else {
                    operation.compute(place, view, section);
                }
                view.trim();
                at.section += 1;
                at.section == new.len()
            }
            Operation::Column(operation) => {
                if piece == Piece::Section && operation.prepare(*chunk, view) {
                    return false;
                }
                operation.compute(*chunk, view, new);
                true
            }
            // The engine runs a search before there is a chunk to compute.
            Operation::Search(_) => true,
        }
    }

    /// Takes over what differs from the old content.
    fn finish(&mut self) -> Column {
        let mut column = Column::empty(self.number, self.chunk);
        let old = self.view.column(self.chunk);
        let is_packed = old.is_some_and(|old| old.packed.is_some());
        column.sections.reserve_exact(self.new.len());
        column.changed.reserve_exact(self.new.len());
        for mut section in std::mem::take(&mut self.new) {
            let allowed = self.allowed.as_deref();
            let terms = self.terms.as_deref();
            if terms.is_some_and(|terms| !terms.keeps_data) {
                section.block_entities.clear();
            }
            let (mut changed, left_out) =
                drop_unchanged(&self.view, self.chunk, allowed, &mut section);
            column.left_out += left_out;
            if changed > 0
                && let Some(forbidden) = &self.forbidden
                && let Some((refused, rest)) = forbidden.refuse(
                    self.view.section(self.chunk.section(section.y)),
                    &mut section,
                )
            {
                column.forbidden.extend(refused);
                changed = rest;
            }
            if changed > 0
                && let Some((refused, rest)) = terms.and_then(|terms| terms.refuse(&mut section))
            {
                column.dues().refused.extend(refused);
                changed = rest;
            }
            if changed > 0 {
                let at = self.chunk.section(section.y);
                if let Some(terms) = terms
                    && let Some(old) = self.view.section(at)
                {
                    let others = self.operation.others(at).map(Box::new);
                    column.dues().bills.push(terms.bill(old, &section, others));
                }
                if is_packed && let Some(old) = self.view.section(at) {
                    column.corrected.push(old.clone());
                }
                column.sections.push(section);
                column.changed.push(changed);
            } else {
                self.spare.push(section);
            }
        }
        column
    }

    /// Where it stands, with so many chunks of the edit computed.
    pub fn standstill(&self, chunks: u64) -> Standstill {
        Standstill {
            section: self.at.section,
            blocks: self.at.blocks,
            answers: self.view.later.as_deref().map_or(0, Later::answers),
            chunks,
        }
    }

    /// Forgets what came of the last piece, which began here.
    fn begin_again(&mut self, from: Place) {
        let end = if self.at.section == from.section && self.at.blocks > from.blocks {
            self.at.blocks
        } else {
            SECTION_BLOCKS
        };
        let again = match &*self.operation {
            Operation::Block(_) => self.new.get_mut(from.section..=from.section),
            _ => Some(&mut self.new[..]),
        };
        let part = BlockSet::from_rows(from.blocks..end);
        for section in again.into_iter().flatten() {
            if part.is_full() {
                section.reset(section.y);
                continue;
            }
            section.blocks.fill_set(&part, StateId::KEEP);
            section.block_entities.retain(|e| !part.contains(e.block));
            if let Some(biomes) = &mut section.biomes {
                biomes.fill_set(&part, BiomeId::KEEP);
            }
        }
        self.at = from;
    }

    /// Does the next piece, and gives the result once there is one.
    fn try_on(&mut self, piece: Piece, last_ns: u64) -> Result<Option<Column>, Failure> {
        if self.cancelled.load(Relaxed) {
            self.spare.append(&mut self.new);
            return Ok(Some(Column::empty(self.number, self.chunk)));
        }
        let from = self.at;
        let is_last = guarded(|| self.compute(piece, last_ns))?;
        if let Some(failure) = self.view.later.as_deref().and_then(Later::take) {
            self.begin_again(from);
            self.put_off = Some(Box::new((&failure).into()));
            return Ok(None);
        }
        if !is_last {
            return Ok(None);
        }
        // Without a failure by now, none has touched this chunk.
        if let Some(failure) = self.operation.failure() {
            return Err(failure.into());
        }
        let column = guarded(|| self.finish())?;
        self.view.failure().map_or(Ok(Some(column)), Err)
    }

    pub fn into_computed(mut self) -> Computed {
        self.view.unpacked = ViewCache::default();
        let empty = Column::empty(self.number, self.chunk);
        let mut column = self.computed.unwrap_or(Ok(empty));
        if let Ok(column) = &mut column {
            column.permit = Some(self.permit);
        }
        Computed {
            number: self.number,
            column,
            spare: self.spare,
            view: self.view,
        }
    }
}

impl Job for Compute {
    fn go_on(&mut self, piece: Piece, last_ns: u64) -> bool {
        self.computed = self.try_on(piece, last_ns).transpose();
        self.computed.is_none() && self.put_off.is_none()
    }

    fn done(self) -> Content {
        if self.put_off.is_some() {
            return Content::PutOff(Box::new(self));
        }
        Content::Computed(Box::new(self.into_computed()))
    }
}

/// Leaves only what differs from the old content and may be changed. Answers how many positions
/// that are, by their block or their biome, and how many may not be changed.
fn drop_unchanged(
    view: &View,
    chunk: ChunkPos,
    allowed: Option<&dyn Allowed>,
    new: &mut SectionContent,
) -> (u32, u32) {
    let Some(old) = view.section(chunk.section(new.y)) else {
        return (0, 0);
    };
    let mut changed = new.blocks.keep_unchanged(&old.blocks);
    new.block_entities.retain(|entity| {
        let keep = changed.contains(entity.block) || !old.block_entities.contains(entity);
        if keep {
            // Perhaps only the data changes.
            changed.insert(entity.block);
        }
        keep
    });
    let left_out = allowed.map_or(0, |allowed| {
        leave_out(allowed, chunk.section(new.y), old, new, &mut changed)
    });
    if new.biomes.is_some() {
        let differing = new.differing_biomes(old);
        new.keep_other_biomes(&differing);
        changed.unite(&differing);
    }
    (changed.count(), left_out)
}

/// What a chunk costs.
#[derive(Debug, Default)]
pub(super) struct Dues {
    /// For each section.
    pub bills: Vec<Bill>,
    /// What it was to place where something else is now that costs more. This is left as it is.
    pub given_up: Vec<SectionContent>,
    /// The blocks that no item places, and how many were left out.
    pub refused: Refused,
}

impl Column {
    /// What its sections cost; nothing if the edit does not pay.
    pub fn bills(&self) -> &[Bill] {
        self.dues.as_ref().map_or(&[], |dues| &dues.bills)
    }

    pub fn dues(&mut self) -> &mut Dues {
        self.dues.get_or_insert_default()
    }

    pub const fn empty(number: u64, chunk: ChunkPos) -> Self {
        Self {
            number,
            chunk,
            sections: Vec::new(),
            changed: Vec::new(),
            left_out: 0,
            forbidden: Vec::new(),
            written: 0,
            old: None,
            corrected: Vec::new(),
            corrections: 0,
            dues: None,
            permit: None,
        }
    }

    pub fn is_written(&self) -> bool {
        self.written == self.sections.len()
    }

    /// The [`units`] of what is not written yet.
    pub fn units_left(&self) -> u64 {
        let rest = self.changed.iter().skip(self.written);
        rest.map(|&changed| units(changed)).sum()
    }

    /// The sections that are not written yet.
    pub fn unwritten(&self) -> impl Iterator<Item = SectionPos> + '_ {
        let rest = self.sections.iter().skip(self.written);
        rest.map(|section| self.chunk.section(section.y))
    }

    /// Whether one of these heights is still to be written.
    pub fn has_unwritten(&self, heights: &[i32]) -> bool {
        self.unwritten().any(|at| heights.contains(&at.y))
    }

    /// Puts the unwritten sections at these heights before the others and answers their number.
    pub fn bring_forward(&mut self, heights: &[i32]) -> usize {
        let mut place = self.written;
        for at in self.written..self.sections.len() {
            if heights.contains(&self.sections[at].y) {
                self.sections[place..=at].rotate_right(1);
                self.changed[place..=at].rotate_right(1);
                let dues = self.dues.as_mut();
                if let Some(bills) = dues.and_then(|dues| dues.bills.get_mut(place..=at)) {
                    bills.rotate_right(1);
                }
                place += 1;
            }
        }
        place - self.written
    }

    /// Turns old content of the chunk into what it is once this is written.
    pub fn lay_over(&self, old: &mut [SectionContent]) {
        for new in self.sections.iter().skip(self.written) {
            if let Some(old) = old.iter_mut().find(|old| old.y == new.y) {
                old.lay_over(new);
            }
        }
    }

    /// The content that the recorder knows as the old one.
    pub fn old_section(&self, y: i32) -> Option<&SectionContent> {
        let corrected = self.corrected.iter().find(|section| section.y == y);
        corrected.or_else(|| self.old.as_ref()?.section(y))
    }

    /// What the recorder shall take for the old content: where the chunk has given up a block, the
    /// new one, so an undo does not see a change there. `None` if there is nothing of this kind.
    pub fn as_recorded(&self, old: &[SectionContent]) -> Option<Vec<SectionContent>> {
        let given_up = self.dues.as_ref().map(|dues| &dues.given_up);
        let all_given_up = given_up.filter(|given_up| !given_up.is_empty())?;
        let mut old = old.to_vec();
        for section in &mut old {
            for given_up in all_given_up.iter().filter(|given| given.y == section.y) {
                let (entities, new) = (&given_up.block_entities, &given_up.blocks);
                let blocks = new.blocks_where(|state| state != StateId::KEEP);
                for block in blocks.iter() {
                    section.blocks.set(block, new.get(block));
                }
                let known = &mut section.block_entities;
                known.retain(|entity| !blocks.contains(entity.block));
                known.extend(entities.iter().cloned());
            }
        }
        Some(old)
    }

    /// Makes out all bills anew.
    pub fn bill(&mut self, terms: &Terms) {
        for place in 0..self.bills().len() {
            let others = self.dues().bills[place].others.take();
            let new = &self.sections[place];
            let old = self.old_section(new.y);
            let bill = old.map(|old| terms.bill(old, new, others));
            self.dues().bills[place] = bill.unwrap_or_default();
        }
    }

    /// Lets only the first `limit` positions change.
    pub fn cut(&mut self, limit: u64) {
        let mut left = limit;
        for (section, changed) in self.sections.iter_mut().zip(&mut self.changed) {
            if u64::from(*changed) > left {
                let mut kept = 0;
                for block in BlockIndex::all() {
                    let data = section.block_entities.iter().any(|e| e.block == block);
                    let biomes = section.biomes.as_ref();
                    let biome = biomes.is_some_and(|b| b.get(block) != BiomeId::KEEP);
                    if section.blocks.get(block) == StateId::KEEP && !data && !biome {
                        continue;
                    }
                    if u64::from(kept) < left {
                        kept += 1;
                    } else {
                        section.blocks.set(block, StateId::KEEP);
                        section.block_entities.retain(|e| e.block != block);
                        if let Some(biomes) = &mut section.biomes {
                            biomes.set(block, BiomeId::KEEP);
                        }
                    }
                }
                *changed = kept;
            }
            left -= u64::from(*changed);
        }
    }
}

impl Record {
    /// Records the next correction or chunk. Answers whether there are more.
    fn record(&mut self) -> Result<bool, super::RecordError> {
        let number = self.recorded;
        self.recorded += 1;
        if let Some(Correction { chunk, old, column }) = self.corrections.get(number) {
            let other = column.as_ref().and_then(|column| column.as_recorded(old));
            self.recorder
                .correct(*chunk, other.as_ref().unwrap_or(old))?;
            return Ok(true);
        }
        if let Some(column) = self.columns.get(number - self.corrections.len()) {
            let changes: Vec<_> = column
                .sections
                .iter()
                .filter_map(|new| {
                    let old = column.old_section(new.y)?;
                    Some(Change { old, new })
                })
                .collect();
            if !changes.is_empty() {
                self.recorder.record(column.chunk, &changes)?;
            }
            return Ok(true);
        }
        if self.flush {
            self.recorder.flush()?;
        }
        Ok(false)
    }
}

impl Job for Record {
    fn go_on(&mut self, _: Piece, _: u64) -> bool {
        let result = guarded(|| self.record()).and_then(|result| result.map_err(Failure::Record));
        match result {
            Ok(has_more) => has_more,
            Err(failure) => {
                self.result = Err(failure);
                false
            }
        }
    }

    fn done(self) -> Content {
        Content::Recorded(Box::new(self))
    }
}

/// Lets the recorder finish and answers the summary to report.
pub(super) fn close(
    mut recorder: Box<dyn Recorder>,
    mut summary: Summary,
    unwritten: &[SectionPos],
) -> Summary {
    let result = guarded(|| recorder.finish(&summary, unwritten));
    if let Err(failure) = result.and_then(|result| result.map_err(Failure::Record)) {
        summary.end = End::Failed(failure);
    }
    summary
}

/// Whether two contents are equal. The server gives an unchanged section with the same palette
/// again, so the slow comparison is rare.
pub(super) fn is_same(one: &SectionContent, two: &SectionContent) -> bool {
    fn section<T: Copy + Eq>(one: &Section<T>, two: &Section<T>) -> bool {
        one.palette() == two.palette() && one.indices() == two.indices() || one == two
    }
    let biomes = match (&one.biomes, &two.biomes) {
        (Some(one), Some(two)) => section(one, two),
        _ => true,
    };
    biomes && section(&one.blocks, &two.blocks) && one.block_entities == two.block_entities
}
