//! Writes the history of an edit while it runs.

use super::file::{Ending, Journal, section_key};
use super::frame::{Head, Kind};
use super::{EditInfo, History, KeepLimits, Paid, Tables};
use crate::common::nbt::EncodedCompound;
use crate::common::pos::{ChunkPos, SectionPos};
use crate::common::section::SectionContent;
use crate::common::storage::Storage;
use crate::engine::{
    Change, End, EntityChange, EntityTruth, Failure, RecordError, Recorder, Summary,
};
use crate::world::Entity;

/// Content for one record. More sections of a chunk go into another one, which bounds the memory
/// for reading.
pub(super) const RECORD_BYTES: usize = 1 << 20;

/// Keeps what an edit replaces. The file is made with the first change, so an edit that changes
/// nothing leaves no trace.
#[derive(Debug)]
pub struct EditRecorder<S: Storage> {
    history: History<S>,
    info: EditInfo,
    tables: Tables,
    limits: KeepLimits,
    paid: Option<Paid>,
    file: Option<Open<S>>,
}

#[derive(Debug)]
struct Open<S: Storage> {
    number: u32,
    /// When it was made, for the ledger.
    since: u64,
    journal: Journal<S::File>,
    /// Whether the file has a place in its folder that survives a power failure.
    is_listed: bool,
    /// Sections that are in the file.
    parts: usize,
    has_entities: bool,
}

impl<S: Storage> EditRecorder<S> {
    pub(super) const fn new(
        history: History<S>,
        info: EditInfo,
        tables: Tables,
        limits: KeepLimits,
    ) -> Self {
        Self {
            history,
            info,
            tables,
            limits,
            paid: None,
            file: None,
        }
    }

    /// Keeps how the edit is paid.
    #[must_use]
    pub fn paid(self, paid: Option<Paid>) -> Self {
        Self { paid, ..self }
    }

    fn open(&mut self) -> Result<&mut Open<S>, RecordError> {
        if self.file.is_none() {
            let since = self.history.now();
            let (number, file) = self.history.create()?;
            let mut journal = Journal::new(file);
            let version = self.tables.states.data_version();
            self.info.write(version, &mut journal.raw);
            journal.add(Head::new(Kind::Info), &self.tables)?;
            if let Some(paid) = &self.paid {
                journal.add_paid(paid, &self.tables)?;
            }
            self.file = Some(Open {
                number,
                since,
                journal,
                is_listed: false,
                parts: 0,
                has_entities: false,
            });
        }
        self.file
            .as_mut()
            .ok_or_else(|| RecordError::Failed("no file".to_owned()))
    }
}

impl<S: Storage> Recorder for EditRecorder<S> {
    fn record(&mut self, chunk: ChunkPos, sections: &[Change<'_>]) -> Result<(), RecordError> {
        let limit = self.limits.bytes;
        let tables = self.tables.clone();
        let Open { journal, parts, .. } = self.open()?;
        let mut head = Head {
            chunk,
            ..Head::new(Kind::Sections)
        };
        for (at, change) in sections.iter().enumerate() {
            let y = height(change.new.y);
            if journal.raw.is_empty() {
                head.heights[0] = y;
                head.changed = 0;
            }
            head.heights[1] = y;
            head.changed += journal.writer.put_change(change, &mut journal.raw);
            if journal.raw.len() >= RECORD_BYTES || at + 1 == sections.len() {
                journal.add(head, &tables)?;
            }
        }
        journal.commit(limit)?;
        *parts += sections.len();
        Ok(())
    }

    fn correct(&mut self, chunk: ChunkPos, old: &[SectionContent]) -> Result<(), RecordError> {
        let limit = self.limits.bytes;
        let tables = self.tables.clone();
        let journal = &mut self.open()?.journal;
        for content in old {
            journal.add_truth(Kind::TrueOld, chunk, content, &tables)?;
        }
        journal.commit(limit)
    }

    fn record_entities(
        &mut self,
        change: EntityChange,
        entities: &[Entity],
    ) -> Result<(), RecordError> {
        let limit = self.limits.bytes;
        let tables = self.tables.clone();
        let open = self.open()?;
        open.journal.add_entities(change, entities, &tables)?;
        open.journal.commit(limit)?;
        open.has_entities = true;
        Ok(())
    }

    fn correct_entities(
        &mut self,
        change: EntityChange,
        truths: &[EntityTruth],
    ) -> Result<(), RecordError> {
        let entity = |truth: &EntityTruth| match truth {
            EntityTruth::Was(entity) => entity.clone(),
            EntityTruth::Gone(uuid) | EntityTruth::Untouched(uuid) => nobody(*uuid),
        };
        let entities: Vec<_> = truths.iter().map(entity).collect();
        self.record_entities(change, &entities)
    }

    fn flush(&mut self) -> Result<(), RecordError> {
        let Some(open) = &mut self.file else {
            return Ok(());
        };
        open.journal.sync()?;
        if !open.is_listed {
            self.history.sync_folder()?;
            open.is_listed = true;
        }
        Ok(())
    }

    fn finish(&mut self, summary: &Summary, unwritten: &[SectionPos]) -> Result<(), RecordError> {
        let Some(open) = &mut self.file else {
            return Ok(());
        };
        // After a failed call `unwritten` also names sections that never came here.
        let is_exact = !matches!(summary.end, End::Failed(Failure::Record(_)));
        let nothing_written = is_exact
            && (summary.changed, summary.entities) == (0, 0)
            && unwritten.len() >= open.parts;
        if (open.parts == 0 && !open.has_entities) || nothing_written {
            self.history.discard(open.number)?;
            self.file = None;
            return Ok(());
        }
        let mut ending = Ending {
            complete: summary.end == End::Done,
            changed: summary.changed,
            unwritten: unwritten.to_vec(),
        };
        ending.unwritten.sort_unstable_by_key(section_key);
        let journal = &mut open.journal;
        // Whatever ended the edit, the way back should be complete: the limit does not count.
        if journal.mend() == Some(RecordError::DiskFull) {
            self.history.free_spare();
        }
        journal.raw.clear();
        ending.write(&mut journal.raw);
        let written = journal
            .add(Head::new(Kind::End), &self.tables)
            .map_err(RecordError::from)
            .and_then(|()| journal.commit(u64::MAX));
        let size = journal.size();
        let flushed = self.flush();
        // Without its ending the edit can be taken back all the same.
        if let Some(Open { number, since, .. }) = self.file.take() {
            let added = self
                .history
                .add(number, &self.info, size, &ending, self.limits);
            self.history.note(&self.info, number, since);
            return written.and(flushed).and(added);
        }
        Ok(())
    }
}

/// Stands for an entity that is not there.
pub(super) fn nobody(uuid: u128) -> Entity {
    Entity {
        uuid,
        pos: [0.0; 3],
        data: EncodedCompound::empty(),
    }
}

/// The height of a section for the head of a record. The game's worlds stay far within.
pub(super) fn height(y: i32) -> i16 {
    i16::try_from(y).unwrap_or(if y < 0 { i16::MIN } else { i16::MAX })
}
