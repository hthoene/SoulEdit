//! The jobs that run in the background, and what they report.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::allowed::leave_out;
use super::budget::units;
use super::entities::EntityJob;
use super::memory::{Memory, Permit};
use super::searching::Search;
use super::view::{OldColumn, View, ViewCache};
use super::waiting::{Packed, Shelf};
use super::{Allowed, Change, EditId, End, Failure, Recorder, Summary};
use crate::common::biome::BiomeId;
use crate::common::pos::{BlockIndex, ChunkPos, SectionPos};
use crate::common::section::SectionContent;
use crate::common::state::StateId;
use crate::op::{Operation, SearchStep};
use crate::world::OldWorld;

/// What a job tells the engine.
#[derive(Debug)]
pub(super) struct Report {
    pub edit: EditId,
    pub content: Content,
}

#[derive(Debug)]
pub(super) enum Content {
    Searched(Box<Search>, Result<SearchStep, Failure>),
    Computed(Box<Computed>),
    Packed(Box<Packing>),
    Recorded(Box<Record>, Result<(), Failure>),
    Entities(Box<EntityJob>, Result<(), Failure>),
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

/// Computes the new sections of a chunk.
#[derive(Debug)]
pub(super) struct Compute {
    pub number: u64,
    pub chunk: ChunkPos,
    pub operation: Arc<Operation>,
    pub allowed: Option<Arc<dyn Allowed>>,
    pub cancelled: Arc<AtomicBool>,
    pub view: View,
    /// One "keep" section for each height the edit may change.
    pub new: Vec<SectionContent>,
    pub permit: Permit,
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
    /// So many of them are written.
    pub written: usize,
    /// What they replace, for the recorder.
    pub old: Option<Arc<OldColumn>>,
    /// Old sections in place of those in `old`: something else has changed them after they were
    /// read, or the chunk was packed.
    pub corrected: Vec<SectionContent>,
    /// How often that happened.
    pub corrections: u8,
    pub permit: Option<Permit>,
}

/// Hands old content to the recorder.
#[derive(Debug)]
pub(super) struct Record {
    pub recorder: Box<dyn Recorder>,
    pub corrections: Vec<Correction>,
    pub columns: Vec<Column>,
    pub flush: bool,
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

    /// The job of one chunk.
    pub fn run(&self, report: impl Fn(Computed)) {
        let mut turns = self.turns();
        turns.due += 1;
        if turns.busy {
            return;
        }
        while turns.due > 0
            && let Some(compute) = turns.waiting.pop_front()
        {
            turns.due -= 1;
            turns.busy = true;
            drop(turns);
            report(compute.run());
            turns = self.turns();
        }
        turns.busy = false;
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
                _permit: permit,
            }),
            Ok(Err(error)) => Err(Failure::Record(error)),
            Err(failure) => Err(failure),
        });
        self
    }
}

impl Compute {
    pub fn run(self) -> Computed {
        let Self {
            number,
            chunk,
            operation,
            allowed,
            cancelled,
            mut view,
            mut new,
            permit,
        } = self;
        let mut column = Column::empty(number, chunk);
        column.permit = Some(permit);
        let mut spare = Vec::new();
        let computed = if cancelled.load(Relaxed) {
            Ok(())
        } else {
            guarded(|| match &*operation {
                Operation::Block(operation) => {
                    for section in &mut new {
                        operation.compute(chunk.section(section.y), &view, section);
                        view.trim();
                    }
                }
                Operation::Column(operation) => operation.compute(chunk, &view, &mut new),
                // The engine runs a search before there is a chunk to compute.
                Operation::Search(_) => {}
            })
            // Without a failure by now, none has touched this chunk.
            .and_then(|()| match operation.failure() {
                Some(failure) => Err(Failure::Formula(failure.clone())),
                None => Ok(()),
            })
        };
        let is_packed = view.column(chunk).is_some_and(|old| old.packed.is_some());
        let computed = computed.and_then(|()| {
            guarded(|| {
                column.sections.reserve_exact(new.len());
                column.changed.reserve_exact(new.len());
                for mut section in new {
                    let (changed, left_out) =
                        drop_unchanged(&view, chunk, allowed.as_deref(), &mut section);
                    column.left_out += left_out;
                    if changed > 0 {
                        if is_packed && let Some(old) = view.section(chunk.section(section.y)) {
                            column.corrected.push(old.clone());
                        }
                        column.sections.push(section);
                        column.changed.push(changed);
                    } else {
                        spare.push(section);
                    }
                }
            })
        });
        let computed = computed.and_then(|()| view.failure().map_or(Ok(()), Err));
        view.unpacked = ViewCache::default();
        Computed {
            number,
            column: computed.map(|()| column),
            spare,
            view,
        }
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

impl Column {
    pub const fn empty(number: u64, chunk: ChunkPos) -> Self {
        Self {
            number,
            chunk,
            sections: Vec::new(),
            changed: Vec::new(),
            left_out: 0,
            written: 0,
            old: None,
            corrected: Vec::new(),
            corrections: 0,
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
    pub fn run(mut self) -> (Self, Result<(), Failure>) {
        let result = guarded(|| self.record()).and_then(|result| result.map_err(Failure::Record));
        (self, result)
    }

    fn record(&mut self) -> Result<(), super::RecordError> {
        for Correction { chunk, old, .. } in &self.corrections {
            self.recorder.correct(*chunk, old)?;
        }
        for column in &self.columns {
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
        }
        if self.flush {
            self.recorder.flush()
        } else {
            Ok(())
        }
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
