//! Undo and redo: an operation that takes its blocks from the file of an edit, and a recorder that
//! adds to this file what the world holds instead of what the edit had left there.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::content::set_values;
use super::file::{Contents, Journal};
use super::frame::{Kind, Place, Record};
use super::reading::{Correcting, put};
use super::recorder::nobody;
use super::{Direction, EditInfo, Entry, History, HistoryError, Tables};
use crate::common::bytes::Bytes;
use crate::common::pos::{BlockBox, ChunkPos, SECTION_BLOCKS, SectionPos};
use crate::common::section::{BlockEntity, BlockSet, Section, SectionContent};
use crate::common::state::StateId;
use crate::common::storage::Storage;
use crate::engine::{Change, End, EntityChange, EntityTruth, RecordError, Recorder, Summary};
use crate::op::{ColumnOperation, EntityOperation, Operation, Reach, is_sparse};
use crate::world::{Entity, OldWorld};

/// An undo or redo, ready to run as an edit. It needs no limit.
#[derive(Debug)]
pub struct Replay {
    /// The edit it is about; its world is where this has to run.
    pub info: EditInfo,
    /// Changes the blocks.
    pub operation: Operation,
    /// Marks the edit as taken back or repeated in the end.
    pub recorder: Box<dyn Recorder>,
    /// The entities to remove and to bring back.
    pub entities: Option<Box<dyn EntityOperation>>,
    /// Chunks that the edit has changed and this leaves out, because they are gone.
    pub gone: usize,
}

/// Removes the entities that the edit has added and brings back those it has removed, or the other
/// way round.
#[derive(Debug)]
struct ReplayEntities<S: Storage> {
    shared: Arc<Shared<S>>,
    to_add: Vec<Entity>,
}

/// The file of the edit, for all jobs together.
#[derive(Debug)]
struct Shared<S: Storage> {
    direction: Direction,
    /// Whether a position may already be in its final state because an earlier undo or redo ended
    /// early.
    is_mixed: bool,
    contents: Contents,
    /// Chunks to leave out. The contents do not name them any more, but may have entities there.
    gone: HashSet<ChunkPos>,
    tables: Tables,
    journal: Mutex<Journal<S::File>>,
    /// What went wrong in a job. The next call of the recorder ends the edit with it.
    failed: Mutex<Option<RecordError>>,
    /// Buffers for reuse, one for each job at the same time.
    buffers: Mutex<Vec<Buffers>>,
}

#[derive(Debug)]
struct Buffers {
    record: Record,
    correcting: Correcting,
    old: SectionContent,
    new: SectionContent,
    compared: Section,
}

#[derive(Debug)]
struct ReplayOperation<S: Storage> {
    shared: Arc<Shared<S>>,
    bounds: BlockBox,
}

#[derive(Debug)]
struct ReplayRecorder<S: Storage> {
    shared: Arc<Shared<S>>,
    history: History<S>,
    number: u32,
    /// When it has begun, for the ledger.
    since: u64,
    /// Whether chunks are left out.
    has_gone: bool,
}

impl Replay {
    pub(super) fn new<S: Storage>(
        history: History<S>,
        entry: Entry,
        direction: Direction,
        journal: Journal<S::File>,
        mut contents: Contents,
        tables: Tables,
        gone: HashSet<ChunkPos>,
    ) -> Self {
        let mut left_out = HashSet::new();
        if !gone.is_empty() {
            contents.chunks.retain(|(at, _)| {
                let is_gone = gone.contains(at);
                if is_gone {
                    left_out.insert(*at);
                }
                !is_gone
            });
        }
        let info = contents.info.clone();
        let bounds = contents.bounds.filter(|_| !contents.chunks.is_empty());
        let has_entities = !contents.entities.is_empty();
        let shared = Arc::new(Shared {
            direction,
            is_mixed: entry.is_mixed,
            contents,
            gone,
            tables,
            journal: Mutex::new(journal),
            failed: Mutex::default(),
            buffers: Mutex::default(),
        });
        let operation = bounds.map_or_else(Operation::nothing, |bounds| {
            let shared = Arc::clone(&shared);
            Operation::Column(Box::new(ReplayOperation { shared, bounds }))
        });
        let recorder = ReplayRecorder {
            shared: Arc::clone(&shared),
            since: history.now(),
            history,
            number: entry.number,
            has_gone: !left_out.is_empty(),
        };
        Self {
            info,
            operation,
            recorder: Box::new(recorder),
            entities: has_entities.then(|| {
                let to_add = Vec::new();
                Box::new(ReplayEntities { shared, to_add }) as _
            }),
            gone: left_out.len(),
        }
    }
}

impl<S: Storage> EntityOperation for ReplayEntities<S> {
    fn removed(&mut self) -> Result<Vec<Entity>, RecordError> {
        let [added, removed] = self.shared.entities()?;
        let (to_remove, to_add) = match self.shared.direction {
            Direction::Undo => (added, removed),
            Direction::Redo => (removed, added),
        };
        self.to_add = to_add;
        Ok(to_remove)
    }

    fn added(&mut self) -> Result<Vec<Entity>, RecordError> {
        Ok(std::mem::take(&mut self.to_add))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Whoever panicked with a lock is a job of this edit, which the engine ends.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<S: Storage> Shared<S> {
    fn load(&self, record: &mut Record, place: Place) -> Result<(), HistoryError> {
        record.load(lock(&self.journal).file(), place)?;
        record.unpack()
    }

    /// The entities that the edit has added and those that it has removed.
    fn entities(&self) -> Result<[Vec<Entity>; 2], HistoryError> {
        let load = |record: &mut Record, place| self.load(record, place);
        let mut lists = self.contents.read_entities(load)?;
        if !self.gone.is_empty() {
            for list in &mut lists {
                list.retain(|entity| !self.gone.contains(&entity.chunk()));
            }
        }
        Ok(lists)
    }

    fn fail(&self, error: RecordError) {
        lock(&self.failed).get_or_insert(error);
    }

    fn check(&self) -> Result<(), RecordError> {
        lock(&self.failed).clone().map_or(Ok(()), Err)
    }

    /// Calls `with` for each section of the chunk that the edit has changed: what the world should
    /// hold now and what it shall become. Both are "keep" where the edit changed nothing.
    fn each_section(
        &self,
        chunk: ChunkPos,
        mut with: impl FnMut(
            SectionPos,
            &SectionContent,
            &SectionContent,
            &mut Section,
        ) -> Result<(), RecordError>,
    ) -> Result<(), RecordError> {
        let records = self.contents.records_of(chunk);
        if records.is_empty() {
            return Ok(());
        }
        let mut buffers = lock(&self.buffers).pop().unwrap_or_else(|| Buffers {
            record: Record::default(),
            correcting: Correcting::new(),
            old: SectionContent::keep(0),
            new: SectionContent::keep(0),
            compared: Section::uniform(StateId::KEEP),
        });
        let Buffers {
            record,
            correcting,
            old,
            new,
            compared,
        } = &mut buffers;
        for &(_, place) in records {
            self.load(record, place)?;
            let mut bytes = Bytes(&record.raw);
            while !bytes.is_empty() {
                let meaning = &self.contents.meaning;
                meaning
                    .read_change(place, &mut bytes, old, new)
                    .ok_or(HistoryError::Damaged)?;
                let at = chunk.section(new.y);
                if self.contents.is_unwritten(at) {
                    continue;
                }
                correcting.correct(
                    &self.contents,
                    at,
                    [&mut *old, &mut *new],
                    |record, place| self.load(record, place),
                )?;
                match self.direction {
                    Direction::Undo => with(at, new, old, compared)?,
                    Direction::Redo => with(at, old, new, compared)?,
                }
            }
        }
        lock(&self.buffers).push(buffers);
        Ok(())
    }

    /// Adds what the world really holds to the file where the edit had left something else.
    fn note_truth(
        &self,
        chunk: ChunkPos,
        world: &SectionContent,
        from: &SectionContent,
        to: &SectionContent,
        compared: &mut Section,
    ) -> Result<(), RecordError> {
        let mut blocks = differing_blocks(from, world, compared);
        let mut biomes = from.differing_biomes(world);
        let is_same = blocks.is_empty() && biomes.is_empty();
        if self.is_mixed && !is_same {
            blocks.intersect(&differing_blocks(to, world, compared));
            biomes.intersect(&to.differing_biomes(world));
        }
        if blocks.is_empty() && biomes.is_empty() {
            return Ok(());
        }
        let mut truth = SectionContent::keep(world.y);
        put(&mut truth, world, &blocks, &biomes);
        let kind = match self.direction {
            Direction::Undo => Kind::TrueNew,
            Direction::Redo => Kind::TrueOld,
        };
        let mut journal = lock(&self.journal);
        journal.add_truth(kind, chunk, &truth, &self.tables)?;
        journal.commit(u64::MAX)
    }
}

/// The blocks that are something else in the world than in `expected`, where this is not "keep".
pub(super) fn differing_blocks(
    expected: &SectionContent,
    world: &SectionContent,
    compared: &mut Section,
) -> BlockSet {
    compared.copy_from(&expected.blocks);
    let mut differing = compared.keep_unchanged(&world.blocks);
    if !(expected.block_entities.is_empty() && world.block_entities.is_empty()) {
        let mut data = vec![None; SECTION_BLOCKS];
        for BlockEntity { block, data: known } in &expected.block_entities {
            data[block.get()] = Some(known);
        }
        let mut other = BlockSet::EMPTY;
        for entity in &world.block_entities {
            if data[entity.block.get()].take() != Some(&entity.data) {
                other.insert(entity.block);
            }
        }
        let missing = expected.block_entities.iter().map(|entity| entity.block);
        missing
            .filter(|block| data[block.get()].is_some())
            .for_each(|block| other.insert(block));
        other.intersect(&set_values(&expected.blocks));
        differing.unite(&other);
    }
    differing
}

impl<S: Storage> ReplayOperation<S> {
    fn replace(
        &self,
        chunk: ChunkPos,
        old: &dyn OldWorld,
        into: &mut [SectionContent],
    ) -> Result<(), RecordError> {
        self.shared.each_section(chunk, |at, from, to, compared| {
            let (Some(world), Some(into)) = (
                old.section(at),
                into.iter_mut().find(|section| section.y == at.y),
            ) else {
                // The world has become lower.
                return Ok(());
            };
            self.shared.note_truth(chunk, world, from, to, compared)?;
            let blocks = set_values(&to.blocks);
            let biomes = to.biomes.as_ref().map_or(BlockSet::EMPTY, set_values);
            put(into, to, &blocks, &biomes);
            Ok(())
        })
    }
}

impl<S: Storage> ColumnOperation for ReplayOperation<S> {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let known = &self.shared.contents.chunks;
        let is_listed = !self.shared.gone.is_empty() || is_sparse(&self.bounds, known.len());
        is_listed.then(|| known.iter().map(|&(at, _)| at).collect())
    }

    fn reach(&self) -> Reach {
        Reach {
            biomes: !self.shared.contents.meaning.biomes.is_empty(),
            ..Reach::NONE
        }
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        if let Err(error) = self.replace(at, old, new) {
            // What is computed after this is no longer recorded, and so not written.
            self.shared.fail(error);
        }
    }
}

impl<S: Storage> Recorder for ReplayRecorder<S> {
    fn record(&mut self, _: ChunkPos, _: &[Change<'_>]) -> Result<(), RecordError> {
        // The file has it all; computing has added what was missing.
        self.shared.check()
    }

    fn correct(&mut self, chunk: ChunkPos, old: &[SectionContent]) -> Result<(), RecordError> {
        self.shared.each_section(chunk, |at, from, to, compared| {
            match old.iter().find(|section| section.y == at.y) {
                Some(world) => self.shared.note_truth(chunk, world, from, to, compared),
                None => Ok(()),
            }
        })
    }

    fn record_entities(&mut self, _: EntityChange, _: &[Entity]) -> Result<(), RecordError> {
        // The file has them.
        Ok(())
    }

    fn correct_entities(
        &mut self,
        change: EntityChange,
        truths: &[EntityTruth],
    ) -> Result<(), RecordError> {
        if change == EntityChange::Added {
            // Those that are not added are there, or never will be.
            return Ok(());
        }
        let is_mixed = self.shared.is_mixed;
        let entities: Vec<_> = truths
            .iter()
            .filter_map(|truth| match truth {
                EntityTruth::Was(entity) => Some(entity.clone()),
                // Otherwise an earlier undo or redo may have removed it.
                EntityTruth::Gone(uuid) if !is_mixed => Some(nobody(*uuid)),
                EntityTruth::Gone(_) | EntityTruth::Untouched(_) => None,
            })
            .collect();
        let known_as = match self.shared.direction {
            Direction::Undo => EntityChange::Added,
            Direction::Redo => EntityChange::Removed,
        };
        let mut journal = lock(&self.shared.journal);
        journal.add_entities(known_as, &entities, &self.shared.tables)?;
        journal.commit(u64::MAX)
    }

    fn flush(&mut self) -> Result<(), RecordError> {
        lock(&self.shared.journal).sync()
    }

    fn finish(&mut self, summary: &Summary, _: &[SectionPos]) -> Result<(), RecordError> {
        self.flush()?;
        self.shared.check()?;
        let size = lock(&self.shared.journal).size();
        if summary.end == End::Done {
            let is_mixed = self.has_gone || summary.not_loaded > 0 || summary.left_out > 0;
            let direction = self.shared.direction;
            self.history
                .replayed(self.number, direction, size, is_mixed)?;
            if direction == Direction::Redo {
                // It is the latest change of its blocks now.
                let info = &self.shared.contents.info;
                self.history.note(info, self.number, self.since);
            }
        } else {
            // Another undo or redo goes on.
            self.history
                .change(self.number, |entry| entry.bytes = size)?;
        }
        Ok(())
    }
}

impl From<HistoryError> for RecordError {
    fn from(error: HistoryError) -> Self {
        match error {
            HistoryError::Io(error) => error.into(),
            error => Self::Failed(error.to_string()),
        }
    }
}
