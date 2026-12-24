//! A clipboard that outlives the server: from the memory into its file, and back from there.

use std::io;
use std::sync::Arc;

use super::Clipboard;
use super::content::{Content, Entities, Grid, Missing, Slot, Totals};
use super::file::{ClipFile, ClipWriter, Meaning, Place, Vault, damaged, index_of, read_at};
use crate::common::biome::BiomeId;
use crate::common::bytes::{Bytes, put_block};
use crate::common::pos::{BlockBox, BlockPos};
use crate::common::state::{DataVersion, StateId};
use crate::common::storage::StoredFile;
use crate::engine::Memory;
use crate::history::Tables;
use crate::upgrade::Origin;

/// Sections written in a step.
const SECTIONS_AT_ONCE: usize = 32;
/// Places without a block that a step passes by.
const EMPTY_AT_ONCE: usize = 1 << 14;
/// Places of sections in one record.
const PLACES_AT_ONCE: usize = 1 << 13;

/// Writes a clipboard to disk as a whole. What lies there already stays where it is, unless that is
/// the folder of somebody else.
#[derive(Debug)]
pub struct Storing {
    clipboard: Arc<Clipboard>,
    tables: Tables,
    writer: Option<ClipWriter>,
    /// The number of the next section.
    next: usize,
    places: Vec<(u32, Place)>,
    /// The records with places.
    parts: Vec<Place>,
    sections: u32,
    /// Whether the parts on disk lie in this file, so that they need not be written again.
    goes_on: bool,
}

/// Reads the index of a clipboard on disk. Its sections stay there.
#[derive(Debug)]
pub struct Opening {
    vault: Arc<Vault>,
    name: String,
    tables: Tables,
    memory: Arc<Memory>,
    /// `None` until the first step and once it is over.
    index: Option<Index>,
}

#[derive(Debug)]
struct Index {
    file: (Box<dyn StoredFile>, u64),
    bounds: BlockBox,
    origin: BlockPos,
    totals: Totals,
    entities: Place,
    /// Sections whose places are still to be read.
    left: u32,
    /// The records with places that are still to be read, the next one last.
    parts: Vec<Place>,
    meaning: Meaning,
    slots: Vec<Slot>,
}

impl Storing {
    /// Begins to write a clipboard into a folder, `None` if it is there already or did not
    /// work before. The file takes at most `max_file` bytes. Touches files.
    pub fn new(
        clipboard: Arc<Clipboard>,
        (vault, max_file): (&Arc<Vault>, u64),
        tables: Tables,
    ) -> Result<Option<Self>, Missing> {
        let content = clipboard.content()?;
        if !content.waits_for_disk() {
            return Ok(None);
        }
        let part = content.part_file().filter(|file| file.is_in(vault));
        let goes_on = part.is_some();
        let writer = match part {
            Some(file) => Ok(ClipWriter::go_on(Arc::clone(file), max_file)),
            None => ClipWriter::new(vault, max_file),
        };
        let writer = writer.inspect_err(|_| content.is_refused())?;
        Ok(Some(Self {
            clipboard,
            tables,
            writer: Some(writer),
            next: 0,
            places: Vec::new(),
            parts: Vec::new(),
            sections: 0,
            goes_on,
        }))
    }

    /// Goes on for a millisecond or less; `true` once the file is whole. Then
    /// [`Content::file`] knows it. After that, and after an error, there is nothing more to do.
    /// Touches files.
    pub fn step(&mut self) -> Result<bool, Missing> {
        let result = self.go_on();
        if result.is_err()
            && let Ok(content) = self.clipboard.content()
        {
            content.is_refused();
        }
        result
    }

    fn go_on(&mut self) -> Result<bool, Missing> {
        let content = self.clipboard.content()?;
        let Some(writer) = &mut self.writer else {
            return Ok(true);
        };
        let mut left = SECTIONS_AT_ONCE;
        for (number, slot) in (0..)
            .zip(content.slots())
            .skip(self.next)
            .take(EMPTY_AT_ONCE)
        {
            if left == 0 {
                return Ok(false);
            }
            self.next += 1;
            let place = match slot {
                Slot::Nothing => continue,
                Slot::There(place) if self.goes_on => *place,
                Slot::There(_) => {
                    left -= 1;
                    let at = content.grid().section(self.next - 1);
                    let packed = content.section(at)?.ok_or_else(damaged)?;
                    writer.section(&packed)?
                }
                Slot::Here(packed) => {
                    left -= 1;
                    writer.section(packed)?
                }
            };
            self.places.push((number, place));
            self.sections += 1;
            if self.places.len() == PLACES_AT_ONCE {
                self.parts.push(put_places(writer, &mut self.places)?);
            }
        }
        if self.next < content.slots().len() {
            return Ok(false);
        }
        let entities = match content.all_entities() {
            Entities::There(place) if self.goes_on => *place,
            Entities::There(_) => writer.entities(&content.entities()?)?,
            Entities::Here(entities) => writer.entities(entities)?,
        };
        if !self.places.is_empty() {
            self.parts.push(put_places(writer, &mut self.places)?);
        }
        let mut raw = Vec::new();
        self.put_index(content, entities, &mut raw);
        let writer = self.writer.as_mut().ok_or(Missing::Cancelled)?;
        let index = writer.record(|out| out.append(&mut raw))?;
        writer.close(index)?;
        if let Some(writer) = self.writer.take() {
            content.is_whole_in(writer.finish()?);
        }
        Ok(true)
    }

    fn put_index(&self, content: &Content, entities: Place, out: &mut Vec<u8>) {
        let bounds = self.clipboard.bounds();
        for BlockPos { x, y, z } in [bounds.min(), bounds.max(), self.clipboard.origin()] {
            out.extend([x, y, z].into_iter().flat_map(i32::to_le_bytes));
        }
        out.extend_from_slice(&self.tables.states.data_version().0.to_le_bytes());
        let totals = content.totals();
        for count in [totals.blocks, totals.block_entities, totals.entities] {
            out.extend_from_slice(&count.to_le_bytes());
        }
        out.push(totals.has_biomes.into());
        put_place(entities, out);
        out.extend_from_slice(&self.sections.to_le_bytes());
        put_count(self.parts.len(), out);
        self.parts.iter().for_each(|&part| put_place(part, out));

        let Some(used) = self.writer.as_ref().map(ClipWriter::used) else {
            return;
        };
        put_count(used.states.iter().count(), out);
        for state in used.states.iter() {
            out.extend_from_slice(&state.get().to_le_bytes());
            let name = self.tables.states.text(state).to_string();
            put_block(out, name.as_bytes());
        }
        put_count(used.biomes.len(), out);
        for &number in &used.biomes {
            out.extend_from_slice(&number.to_le_bytes());
            let biome = BiomeId::new(number.into());
            let name = biome.and_then(|biome| self.tables.biomes.name(biome));
            put_block(out, name.unwrap_or_default().as_bytes());
        }
    }
}

fn put_count(count: usize, out: &mut Vec<u8>) {
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    out.extend_from_slice(&count.to_le_bytes());
}

fn put_place(place: Place, out: &mut Vec<u8>) {
    out.extend_from_slice(&place.at.to_le_bytes());
    out.extend_from_slice(&place.length.to_le_bytes());
}

fn put_places(writer: &mut ClipWriter, places: &mut Vec<(u32, Place)>) -> io::Result<Place> {
    writer.record(|out| {
        for (number, place) in places.drain(..) {
            out.extend_from_slice(&number.to_le_bytes());
            put_place(place, out);
        }
    })
}

fn place(bytes: &mut Bytes<'_>) -> Option<Place> {
    Some(Place {
        at: bytes.u64()?,
        length: bytes.u32()?,
    })
}

impl Opening {
    /// Begins to read a file of a folder.
    pub fn new(vault: Arc<Vault>, name: String, tables: Tables, memory: Arc<Memory>) -> Self {
        Self {
            vault,
            name,
            tables,
            memory,
            index: None,
        }
    }

    /// Goes on for a millisecond or two. Answers the clipboard once its index is read. After that,
    /// and after an error, there is nothing more to do. Touches files.
    pub fn step(&mut self) -> io::Result<Option<Clipboard>> {
        let Some(mut index) = self.index.take() else {
            let (mut file, size) = self.vault.open(&self.name)?;
            let place = index_of(&mut *file, size)?;
            let raw = read_at(&mut *file, place)?;
            self.index = Some(self.index((file, size), &raw)?);
            return Ok(None);
        };
        let Some(part) = index.parts.pop() else {
            return self.finish(index).map(Some);
        };
        let raw = read_at(&mut *index.file.0, part)?;
        let mut bytes = Bytes(&raw);
        while !bytes.is_empty() {
            let mut next = || Some((bytes.u32()?, place(&mut bytes)?));
            let (number, place) = next().ok_or_else(damaged)?;
            let slot = usize::try_from(number).ok();
            let slot = slot.and_then(|number| index.slots.get_mut(number));
            *slot.ok_or_else(damaged)? = Slot::There(place);
            index.left = index.left.checked_sub(1).ok_or_else(damaged)?;
        }
        self.index = Some(index);
        Ok(None)
    }

    fn index(&self, file: (Box<dyn StoredFile>, u64), raw: &[u8]) -> io::Result<Index> {
        let mut bytes = Bytes(raw);
        let bytes = &mut bytes;
        let mut head = || {
            let mut corner = || Some(BlockPos::new(bytes.i32()?, bytes.i32()?, bytes.i32()?));
            let (bounds, origin) = (BlockBox::new(corner()?, corner()?), corner()?);
            let version = DataVersion(bytes.i32()?);
            let totals = Totals {
                blocks: bytes.u64()?,
                block_entities: bytes.u64()?,
                entities: bytes.u64()?,
                has_biomes: bytes.u8()? != 0,
            };
            let entities = place(bytes)?;
            let left = bytes.u32()?;
            let count = bytes.u32()?;
            let parts = (0..count).map(|_| place(bytes));
            let mut parts = parts.collect::<Option<Vec<_>>>()?;
            parts.reverse();
            Some((bounds, origin, version, totals, entities, left, parts))
        };
        let head = head().ok_or_else(damaged)?;
        let (bounds, origin, version, totals, entities, left, parts) = head;
        let has_data = totals.block_entities > 0 || totals.entities > 0;
        let now = self.tables.states.data_version();
        let written = Origin::new(version, now, self.tables.upgrade.as_ref());
        if has_data && version != now && !written.is_old() {
            return Err(io::Error::other(
                "the clipboard has data of another version of the game",
            ));
        }
        let mut meaning = Meaning {
            origin: written,
            states: Vec::new(),
            biomes: Vec::new(),
        };
        for _ in 0..bytes.u32().ok_or_else(damaged)? {
            let mut name = || Some((bytes.u16()?, bytes.text()?));
            let (number, name) = name().ok_or_else(damaged)?;
            let state = meaning.origin.state(name, &self.tables.states);
            let state = state.ok_or_else(|| unknown(name))?;
            put(&mut meaning.states, number, state, StateId::KEEP);
        }
        for _ in 0..bytes.u32().ok_or_else(damaged)? {
            let mut name = || Some((bytes.u16()?, bytes.text()?));
            let (number, name) = name().ok_or_else(damaged)?;
            let biome = meaning.origin.biome(name, &self.tables.biomes);
            let biome = biome.ok_or_else(|| unknown(name))?;
            put(&mut meaning.biomes, number, biome, BiomeId::KEEP);
        }
        let count = Grid::of(&bounds).count();
        let count = count.filter(|&count| u32::try_from(count).is_ok());
        let mut slots = Vec::new();
        slots.resize_with(count.ok_or_else(damaged)?, || Slot::Nothing);
        Ok(Index {
            file,
            bounds,
            origin,
            totals,
            entities,
            left,
            parts,
            meaning,
            slots,
        })
    }

    fn finish(&self, index: Index) -> io::Result<Clipboard> {
        if index.left > 0 {
            return Err(damaged());
        }
        let name = self.name.clone();
        let file = ClipFile::known(&self.vault, name, index.file, index.meaning);
        // The player had it already, so it does not have to wait for room.
        let permit = self.memory.take(size_of_val(&*index.slots));
        let whole = (Entities::There(index.entities), index.totals);
        let grid = Grid::of(&index.bounds);
        let content = Content::of_file(grid, index.slots, whole, file, permit);
        let clipboard = Clipboard::new(index.bounds, index.origin);
        clipboard.fill(Ok(content));
        Ok(clipboard)
    }
}

/// Puts a value at a place of a list, with `none` before it where there is nothing.
fn put<T: Copy>(list: &mut Vec<T>, number: u16, value: T, none: T) {
    let at = usize::from(number);
    if at >= list.len() {
        list.resize(at + 1, none);
    }
    list[at] = value;
}

fn unknown(name: &str) -> io::Error {
    io::Error::other(format!("nobody knows {name} here any more"))
}
