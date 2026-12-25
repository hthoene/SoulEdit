//! Old sections that wait: packed in memory, or on disk once those in memory take too much.
//!
//! Only edits that keep much of the old world pack it. Packing, writing and reading back are done
//! by background jobs.

use std::cell::{Cell, OnceCell};
use std::sync::{Arc, Mutex, PoisonError};

use super::memory::{Memory, Permit};
use super::view::OldColumn;
use super::{Failure, RecordError};
use crate::common::biome::BiomeId;
use crate::common::pos::BlockIndex;
use crate::common::section::{PackedContent, SectionContent};
use crate::common::state::StateId;
use crate::common::storage::StoredFile;

/// The sections of a chunk while nobody works with them.
#[derive(Debug)]
pub(super) struct Packed {
    /// The height of the first one.
    from: i32,
    form: Form,
}

#[derive(Debug)]
enum Form {
    Memory(Box<[PackedContent]>),
    /// Where each one starts in the file, and where the last one ends.
    Disk(Arc<Shelf>, Box<[u64]>),
}

/// The file of an edit for sections that wait. It is made with the first of them and deleted with
/// the edit.
#[derive(Debug)]
pub(super) struct Shelf {
    memory: Arc<Memory>,
    file: Mutex<Option<Open>>,
}

#[derive(Debug)]
struct Open {
    name: String,
    file: Box<dyn StoredFile>,
    end: u64,
}

impl Packed {
    /// Packs the sections of a chunk, and writes them to the shelf if those in memory take enough
    /// already. Touches files then.
    pub fn new(
        sections: &[SectionContent],
        memory: &Arc<Memory>,
        shelf: &Arc<Shelf>,
    ) -> Result<(Self, Permit), RecordError> {
        let mut buffer = SectionContent::keep(0);
        let packed: Box<[_]> = sections
            .iter()
            .map(|section| PackedContent::copy_of(section, &mut buffer))
            .collect();
        let bytes = packed.iter().map(PackedContent::bytes).sum();
        let from = sections.first().map_or(0, |section| section.y);
        if let Some(permit) = memory.take_to_wait(bytes) {
            let form = Form::Memory(packed);
            return Ok((Self { from, form }, permit));
        }
        let mut out = Vec::with_capacity(bytes);
        let mut starts = Vec::with_capacity(packed.len() + 1);
        for section in &packed {
            starts.push(out.len() as u64);
            section.write((StateId::get, BiomeId::get), &mut out);
        }
        starts.push(out.len() as u64);
        let at = shelf.append(&out)?;
        for start in &mut starts {
            *start += at;
        }
        let starts: Box<[u64]> = starts.into();
        let permit = memory.take(size_of_val(&*starts));
        let form = Form::Disk(Arc::clone(shelf), starts);
        Ok((Self { from, form }, permit))
    }

    fn len(&self) -> usize {
        match &self.form {
            Form::Memory(sections) => sections.len(),
            Form::Disk(_, starts) => starts.len() - 1,
        }
    }

    fn place(&self, y: i32) -> Option<usize> {
        let place = usize::try_from(y.checked_sub(self.from)?).ok()?;
        (place < self.len()).then_some(place)
    }

    /// The state of a block, if that needs no file.
    pub fn state(&self, y: i32, block: BlockIndex) -> Option<StateId> {
        match &self.form {
            Form::Memory(sections) => Some(sections[self.place(y)?].blocks.get(block)),
            Form::Disk(..) => None,
        }
    }

    /// The working form of a section, `None` if there is none at this height.
    pub fn unpack(&self, y: i32) -> Result<Option<SectionContent>, RecordError> {
        let Some(place) = self.place(y) else {
            return Ok(None);
        };
        let content = match &self.form {
            Form::Memory(sections) => sections[place].unpack(y),
            Form::Disk(shelf, starts) => {
                let bytes = shelf.read(starts[place], starts[place + 1])?;
                let damaged = || RecordError::Failed("waiting blocks came back damaged".to_owned());
                PackedContent::read(&bytes, (StateId::known, BiomeId::known))
                    .ok_or_else(damaged)?
                    .unpack(y)
            }
        };
        Ok(Some(content))
    }
}

impl Shelf {
    pub const fn new(memory: Arc<Memory>) -> Self {
        Self {
            memory,
            file: Mutex::new(None),
        }
    }

    /// Writes bytes and answers where they are.
    pub(super) fn append(&self, bytes: &[u8]) -> Result<u64, RecordError> {
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        if file.is_none() {
            let (name, new) = self.memory.create_file()?;
            *file = Some(Open {
                name,
                file: new,
                end: 0,
            });
        }
        let Some(open) = &mut *file else {
            return Ok(0);
        };
        let at = open.end;
        open.file.write(at, bytes)?;
        open.end += bytes.len() as u64;
        Ok(at)
    }

    pub(super) fn read(&self, from: u64, to: u64) -> Result<Vec<u8>, RecordError> {
        let mut bytes = vec![0; usize::try_from(to - from).unwrap_or(0)];
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(open) = &mut *file {
            open.file.read(from, &mut bytes)?;
        }
        Ok(bytes)
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        let file = self.file.get_mut().unwrap_or_else(PoisonError::into_inner);
        if let Some(Open { name, file, .. }) = file.take() {
            drop(file);
            self.memory.remove_file(&name);
        }
    }
}

/// The sections that a job has unpacked, by chunk and place. They stay until the job lets go of
/// them, because an operation holds references to them.
#[derive(Debug, Default)]
pub(super) struct Unpacked {
    chunks: OnceCell<Box<[Sections]>>,
    count: Cell<usize>,
    /// Why one of them could not be read.
    failure: OnceCell<RecordError>,
}

type Sections = OnceCell<Box<[OnceCell<Option<Box<SectionContent>>>]>>;

impl Unpacked {
    /// A section of the chunk with a number below `chunks`.
    pub fn section(
        &self,
        chunks: usize,
        number: usize,
        column: &OldColumn,
        y: i32,
    ) -> Option<&SectionContent> {
        let packed = column.packed.as_ref()?;
        let place = packed.place(y)?;
        let chunks = self
            .chunks
            .get_or_init(|| (0..chunks).map(|_| OnceCell::new()).collect());
        let sections = chunks
            .get(number)?
            .get_or_init(|| (0..packed.len()).map(|_| OnceCell::new()).collect());
        let section = sections[place].get_or_init(|| match packed.unpack(y) {
            Ok(section) => {
                self.count.update(|count| count + 1);
                section.map(Box::new)
            }
            Err(error) => {
                let _ = self.failure.set(error);
                None
            }
        });
        section.as_deref()
    }

    /// Lets go of all sections if there are more than `most`.
    pub fn trim(&mut self, most: usize) {
        if self.count.get() > most {
            self.chunks = OnceCell::new();
            self.count.set(0);
        }
    }

    /// Why sections were missing. What was computed is wrong then.
    pub fn failure(&self) -> Option<Failure> {
        self.failure.get().cloned().map(Failure::Record)
    }
}
