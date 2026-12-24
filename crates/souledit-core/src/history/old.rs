//! What an edit has replaced, read from its file without taking the edit back.

use std::ops::RangeInclusive;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::content::set_values;
use super::file::Contents;
use super::frame::{Place, Record};
use super::reading::{Correcting, put};
use super::recorder::height;
use super::{EditInfo, HistoryError, Tables};
use crate::common::bytes::Bytes;
use crate::common::pos::{BlockBox, ChunkPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::storage::StoredFile;
use crate::world::Entity;

/// The content that was there before an edit, for example as a backup of what it has cleared. It
/// needs the file of the edit alone, not the list of edits around it, and changes nothing there.
///
/// In memory are only the places of the chunks in the file. Several jobs can read at the same
/// time; they share the file only for the moment of a read. All functions but
/// [`info`](Self::info), [`is_complete`](Self::is_complete), [`bounds`](Self::bounds) and
/// [`chunks`](Self::chunks) touch the file.
#[derive(Debug)]
pub struct OldContent<F> {
    contents: Contents,
    file: Mutex<F>,
    /// Buffers for reuse, one for each job at the same time.
    buffers: Mutex<Vec<Buffers>>,
}

#[derive(Debug)]
struct Buffers {
    record: Record,
    correcting: Correcting,
    old: SectionContent,
    new: SectionContent,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Each read says where it begins, and buffers are filled anew.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<F: StoredFile> OldContent<F> {
    /// Looks through the file of an edit and checks every record. A file that ends in the middle
    /// of one holds what came before, see [`is_complete`](Self::is_complete).
    pub fn read(file: F, tables: &Tables) -> Result<Self, HistoryError> {
        Self::read_from(file, 0, tables)
    }

    /// The same if the first `intact` bytes have to be in order.
    pub(super) fn read_from(
        mut file: F,
        intact: u64,
        tables: &Tables,
    ) -> Result<Self, HistoryError> {
        Ok(Self {
            contents: Contents::read(&mut file, intact, Some(tables))?,
            file: Mutex::new(file),
            buffers: Mutex::default(),
        })
    }

    /// What is known about the edit.
    pub const fn info(&self) -> &EditInfo {
        &self.contents.info
    }

    /// Whether the edit did all it should. Otherwise it was cancelled, failed or was hit by a
    /// crash, and the file holds only what it came to.
    pub fn is_complete(&self) -> bool {
        self.contents.ending.as_ref().is_some_and(|e| e.complete)
    }

    /// All sections with old content lie in this box; `None` if there are none.
    pub const fn bounds(&self) -> Option<BlockBox> {
        self.contents.bounds
    }

    /// The chunks with old content, sorted, each once.
    pub fn chunks(&self) -> impl Iterator<Item = ChunkPos> {
        let same = |(a, _): &(ChunkPos, Place), (b, _): &(ChunkPos, Place)| a == b;
        let groups = self.contents.chunks.chunk_by(same);
        groups.filter_map(|group| group.first().map(|&(at, _)| at))
    }

    /// Calls `with` for each section at these heights that the edit was about, with what was
    /// there; "keep" where the edit changed nothing. Also for sections that it never came to
    /// write: what was there is right for them as well.
    ///
    /// The sections of a chunk lie together in the file, so it is quicker to ask for all of them
    /// at once.
    pub fn each_section(
        &self,
        chunk: ChunkPos,
        heights: RangeInclusive<i32>,
        mut with: impl FnMut(&SectionContent),
    ) -> Result<(), HistoryError> {
        let (low, high) = (height(*heights.start()), height(*heights.end()));
        let records = self.contents.records_of(chunk).iter();
        let mut records = records
            .filter(|(_, place)| place.heights[0] <= high && low <= place.heights[1])
            .peekable();
        if records.peek().is_none() {
            return Ok(());
        }
        let mut buffers = lock(&self.buffers).pop().unwrap_or_else(|| Buffers {
            record: Record::default(),
            correcting: Correcting::new(),
            old: SectionContent::keep(0),
            new: SectionContent::keep(0),
        });
        let Buffers {
            record,
            correcting,
            old,
            new,
        } = &mut buffers;
        for &(_, place) in records {
            self.load(record, place)?;
            let mut bytes = Bytes(&record.raw);
            while !bytes.is_empty() {
                self.contents
                    .meaning
                    .read_change(place, &mut bytes, old, new)
                    .ok_or(HistoryError::Damaged)?;
                if !heights.contains(&old.y) {
                    continue;
                }
                let at = chunk.section(old.y);
                let load = |record: &mut Record, place| self.load(record, place);
                correcting.correct(&self.contents, at, [&mut *old, &mut *new], load)?;
                with(old);
            }
        }
        lock(&self.buffers).push(buffers);
        Ok(())
    }

    /// Puts the old content over sections of a chunk, whatever they hold; the rest of them stays.
    /// After an error only some of them may have it.
    pub fn lay_over(
        &self,
        chunk: ChunkPos,
        sections: &mut [SectionContent],
    ) -> Result<(), HistoryError> {
        let heights = sections.iter().map(|section| section.y);
        let Some((low, high)) = heights.clone().min().zip(heights.max()) else {
            return Ok(());
        };
        self.each_section(chunk, low..=high, |old| {
            if let Some(into) = sections.iter_mut().find(|section| section.y == old.y) {
                let blocks = set_values(&old.blocks);
                let biomes = old.biomes.as_ref().map_or(BlockSet::EMPTY, set_values);
                put(into, old, &blocks, &biomes);
            }
        })
    }

    /// The entities that the edit has removed, as they were then.
    pub fn removed_entities(&self) -> Result<Vec<Entity>, HistoryError> {
        let load = |record: &mut Record, place| self.load(record, place);
        let [_, removed] = self.contents.read_entities(load)?;
        Ok(removed)
    }

    fn load(&self, record: &mut Record, place: Place) -> Result<(), HistoryError> {
        record.load(&mut *lock(&self.file), place)?;
        record.unpack()
    }
}
