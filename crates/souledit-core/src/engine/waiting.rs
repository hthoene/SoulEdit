//! Old sections that wait: packed in memory, or on disk once those in memory take too much.
//!
//! Only edits that keep much of the old world pack it. Packing, writing and reading back are done
//! by background jobs.

use std::cell::{Cell, OnceCell};
use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use super::memory::{Memory, Permit};
use super::view::OldColumn;
use super::{Failure, RecordError};
use crate::common::biome::BiomeId;
use crate::common::bytes::{Bytes, put_block};
use crate::common::nbt::{EncodedCompound, Limits};
use crate::common::pos::BlockIndex;
use crate::common::section::{BlockEntity, PackedSection, Section, SectionContent};
use crate::common::state::StateId;
use crate::common::storage::{Storage, StoredFile};

/// More than the data of one block entity ever takes.
const NBT_LIMITS: Limits = Limits::of_bytes(256 << 20);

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

#[derive(Debug)]
struct PackedContent {
    blocks: PackedSection,
    block_entities: Vec<BlockEntity>,
    biomes: Option<PackedSection<BiomeId>>,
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

/// A place for files, whatever its kind.
pub(super) trait Shelves: std::fmt::Debug + Send + Sync {
    fn create(&self, name: &str) -> io::Result<Box<dyn StoredFile>>;
    fn remove(&self, name: &str) -> io::Result<()>;
    fn clear(&self) -> io::Result<()>;
}

impl<S: Storage> Shelves for S {
    fn create(&self, name: &str) -> io::Result<Box<dyn StoredFile>> {
        Ok(Box::new(Storage::create(self, name)?))
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        Storage::remove(self, name)
    }

    fn clear(&self) -> io::Result<()> {
        let names = self.names()?;
        names
            .iter()
            .try_for_each(|name| Storage::remove(self, name))
    }
}

impl PackedContent {
    /// Packs a content without changing it; `buffer` is only for work.
    fn new(content: &SectionContent, buffer: &mut SectionContent) -> Self {
        buffer.blocks.copy_from(&content.blocks);
        Self {
            blocks: PackedSection::pack(&mut buffer.blocks),
            block_entities: content.block_entities.clone(),
            biomes: content.biomes.as_ref().map(|biomes| {
                let buffer = buffer.biomes_mut();
                buffer.copy_from(biomes);
                PackedSection::pack(buffer)
            }),
        }
    }

    fn bytes(&self) -> usize {
        let entities = self
            .block_entities
            .iter()
            .map(|entity| size_of::<BlockEntity>() + entity.data.as_bytes().len());
        self.blocks.bytes()
            + self.biomes.as_ref().map_or(0, PackedSection::bytes)
            + entities.sum::<usize>()
    }

    fn unpack(&self, y: i32) -> SectionContent {
        let mut content = SectionContent::keep(y);
        self.blocks.unpack(&mut content.blocks);
        content.block_entities.clone_from(&self.block_entities);
        content.biomes = self.biomes.as_ref().map(|packed| {
            let mut biomes = Section::uniform(BiomeId::KEEP);
            packed.unpack(&mut biomes);
            biomes
        });
        content
    }

    fn write(&self, out: &mut Vec<u8>) {
        self.blocks.write(StateId::get, out);
        out.push(u8::from(self.biomes.is_some()));
        if let Some(biomes) = &self.biomes {
            biomes.write(BiomeId::get, out);
        }
        for entity in &self.block_entities {
            let block = u16::try_from(entity.block.get()).unwrap_or(u16::MAX);
            out.extend_from_slice(&block.to_le_bytes());
            put_block(out, entity.data.as_bytes());
        }
    }

    /// `None` if the bytes make no sense.
    fn read(bytes: &[u8]) -> Option<Self> {
        let bytes = &mut Bytes(bytes);
        let blocks = PackedSection::read(bytes, |id| StateId::new(id.into()))?;
        let biomes = match bytes.u8()? {
            0 => None,
            _ => Some(PackedSection::read(bytes, |id| BiomeId::new(id.into()))?),
        };
        let mut block_entities = Vec::new();
        while !bytes.is_empty() {
            let block = BlockIndex::new(bytes.u16()?.into())?;
            let data = EncodedCompound::from_bytes(bytes.block()?, NBT_LIMITS).ok()?;
            block_entities.push(BlockEntity { block, data });
        }
        Some(Self {
            blocks,
            block_entities,
            biomes,
        })
    }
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
            .map(|section| PackedContent::new(section, &mut buffer))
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
            section.write(&mut out);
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
                PackedContent::read(&bytes).ok_or_else(damaged)?.unpack(y)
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
    fn append(&self, bytes: &[u8]) -> Result<u64, RecordError> {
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

    fn read(&self, from: u64, to: u64) -> Result<Vec<u8>, RecordError> {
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
