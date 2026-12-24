//! One history file: writing records, and finding out what a file holds.

use std::io;

use super::content::{Meaning, Writer};
use super::frame::{Head, Kind, PREFACE, Packer, Place, Records};
use super::paid::{Moves, Paid};
use super::recorder::{RECORD_BYTES, height};
use super::{EditInfo, HistoryError, Tables};
use crate::common::bytes::{Bytes, put_block};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos, SectionPos};
use crate::common::section::SectionContent;
use crate::common::state::DataVersion;
use crate::common::storage::StoredFile;
use crate::engine::{EntityChange, RecordError};
use crate::upgrade::Origin;
use crate::world::Entity;

/// The file of an edit while something is added to it.
#[derive(Debug)]
pub(super) struct Journal<F> {
    file: F,
    /// What is written whole. A record that came to an end too early lies behind it and is
    /// written over or cut off.
    size: u64,
    is_synced: bool,
    /// The error after which nothing is added any more.
    broken: Option<RecordError>,
    pub writer: Writer,
    packer: Packer,
    /// The content of the next record.
    pub raw: Vec<u8>,
    out: Vec<u8>,
}

/// What ends an edit's records.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Ending {
    /// Whether the edit did all it should.
    pub complete: bool,
    pub changed: u64,
    /// Sections that were recorded but never written, in order.
    pub unwritten: Vec<SectionPos>,
}

/// What a file holds, and where.
#[derive(Debug)]
pub(super) struct Contents {
    pub info: EditInfo,
    pub meaning: Meaning,
    /// The records of each chunk, sorted by it.
    pub chunks: Vec<(ChunkPos, Place)>,
    /// The sections whose first record is not the whole truth, sorted by them, then by age.
    pub corrections: Vec<(SectionPos, Place, Kind)>,
    pub entities: Vec<Place>,
    /// From the lowest section of any record to the highest one.
    pub bounds: Option<BlockBox>,
    pub ending: Option<Ending>,
    /// How the edit was paid, if it was.
    pub paid: Option<Paid>,
    /// Where it is taken back, if the file says so.
    pub moves: Option<Moves>,
    /// Blocks changed according to the records.
    pub changed: u64,
    /// Where the last whole record ends.
    pub size: u64,
}

impl From<io::Error> for RecordError {
    fn from(error: io::Error) -> Self {
        use io::ErrorKind::{FileTooLarge, QuotaExceeded, StorageFull};
        match error.kind() {
            StorageFull | QuotaExceeded => Self::DiskFull,
            FileTooLarge => Self::TooLarge,
            _ => Self::Failed(error.to_string()),
        }
    }
}

impl<F: StoredFile> Journal<F> {
    /// Starts an empty file. Nothing is written yet.
    pub fn new(file: F) -> Self {
        Self {
            file,
            size: 0,
            is_synced: true,
            broken: None,
            writer: Writer::new(),
            packer: Packer::new(),
            raw: Vec::new(),
            out: PREFACE.to_vec(),
        }
    }

    /// Goes on with a file that holds `contents`; what lies behind them is written over.
    pub fn resume(file: F, contents: &Contents, tables: &Tables) -> io::Result<Self> {
        let mut journal = Self::new(file);
        journal.size = contents.size;
        journal.out.clear();
        journal.writer.know(&contents.meaning);
        let now = tables.states.data_version();
        let last = contents.meaning.origins.last();
        if last.is_some_and(|(_, origin)| origin.version() != now) {
            // What follows is of this version.
            contents.info.write(now, &mut journal.raw);
            journal.add(Head::new(Kind::Info), tables)?;
        }
        Ok(journal)
    }

    pub const fn size(&self) -> u64 {
        self.size
    }

    pub const fn file(&mut self) -> &mut F {
        &mut self.file
    }

    /// Makes a record of `raw`, with the names it needs before it. It is written with
    /// [`commit`](Self::commit).
    pub fn add(&mut self, head: Head, tables: &Tables) -> io::Result<()> {
        let Self {
            writer,
            packer,
            raw,
            out,
            ..
        } = self;
        let (states, biomes) = (&mut writer.states.new, &mut writer.biomes.new);
        if !states.is_empty() || !biomes.is_empty() {
            let mut names = Vec::new();
            for count in [states.len(), biomes.len()] {
                names.extend_from_slice(&u32::try_from(count).unwrap_or(u32::MAX).to_le_bytes());
            }
            for state in states.drain(..) {
                put_block(&mut names, tables.states.text(state).to_string().as_bytes());
            }
            for biome in biomes.drain(..) {
                put_block(
                    &mut names,
                    tables.biomes.name(biome).unwrap_or("").as_bytes(),
                );
            }
            packer.pack(Head::new(Kind::Names), &names, out)?;
        }
        packer.pack(head, raw, out)?;
        raw.clear();
        Ok(())
    }

    /// Makes a record of what a section really holds, in place of what is known.
    pub fn add_truth(
        &mut self,
        kind: Kind,
        chunk: ChunkPos,
        content: &SectionContent,
        tables: &Tables,
    ) -> io::Result<()> {
        self.writer.put_content(content, &mut self.raw);
        let head = Head {
            chunk,
            heights: [height(content.y); 2],
            ..Head::new(kind)
        };
        self.add(head, tables)
    }

    /// Makes records of entities. They count in place of those with the same ids before them.
    pub fn add_entities(
        &mut self,
        change: EntityChange,
        entities: &[Entity],
        tables: &Tables,
    ) -> io::Result<()> {
        for part in entities.chunk_by({
            // Of bounded size, as reading takes a whole record.
            let mut bytes = 0;
            move |entity, _| {
                bytes += entity.bytes();
                let has_room = bytes < RECORD_BYTES;
                if !has_room {
                    bytes = 0;
                }
                has_room
            }
        }) {
            Writer::put_entities(change, part, &mut self.raw);
            self.add(Head::new(Kind::Entities), tables)?;
        }
        Ok(())
    }

    /// Writes the records made since the last time, if the file does not grow beyond `limit`.
    /// After an error the file keeps what it had, and nothing more is added.
    pub fn commit(&mut self, limit: u64) -> Result<(), RecordError> {
        if let Some(error) = &self.broken {
            return Err(error.clone());
        }
        let size = self.size + self.out.len() as u64;
        let result = if size > limit {
            Err(RecordError::TooLarge)
        } else {
            self.file.write(self.size, &self.out).map_err(Into::into)
        };
        self.out.clear();
        if let Err(error) = result {
            // Should this fail too, reading stops at the unfinished record.
            let _ = self.file.truncate(self.size);
            self.broken = Some(error.clone());
            return Err(error);
        }
        self.size = size;
        self.is_synced = false;
        Ok(())
    }

    /// Makes sure that everything so far survives a power failure.
    pub fn sync(&mut self) -> Result<(), RecordError> {
        if !self.is_synced {
            self.file.sync()?;
            self.is_synced = true;
        }
        Ok(())
    }

    /// Lets the ending be written after an error, and answers that error.
    pub const fn mend(&mut self) -> Option<RecordError> {
        self.broken.take()
    }
}

impl EditInfo {
    pub(super) fn write(&self, version: DataVersion, raw: &mut Vec<u8>) {
        raw.extend_from_slice(&self.id.to_le_bytes());
        raw.extend_from_slice(&self.player.to_le_bytes());
        raw.extend_from_slice(&self.time_ms.to_le_bytes());
        raw.extend_from_slice(&self.seed.to_le_bytes());
        raw.extend_from_slice(&version.0.to_le_bytes());
        for BlockPos { x, y, z } in [self.bounds.min(), self.bounds.max()] {
            for coordinate in [x, y, z] {
                raw.extend_from_slice(&coordinate.to_le_bytes());
            }
        }
        put_block(raw, self.world.as_bytes());
        put_block(raw, self.command.as_bytes());
    }

    /// With the version of the game that has written what follows.
    fn read(raw: &[u8]) -> Option<(Self, DataVersion)> {
        let mut bytes = Bytes(raw);
        let id = bytes.u128()?;
        let player = bytes.u128()?;
        let time_ms = bytes.u64()?;
        let seed = bytes.u64()?;
        let version = DataVersion(bytes.i32()?);
        let mut corner = || Some(BlockPos::new(bytes.i32()?, bytes.i32()?, bytes.i32()?));
        let bounds = BlockBox::new(corner()?, corner()?);
        let info = Self {
            id,
            player,
            time_ms,
            seed,
            bounds,
            world: bytes.text()?.to_owned(),
            command: bytes.text()?.to_owned(),
        };
        Some((info, version))
    }
}

impl Ending {
    pub fn write(&self, raw: &mut Vec<u8>) {
        raw.push(u8::from(self.complete));
        raw.extend_from_slice(&self.changed.to_le_bytes());
        for SectionPos { x, y, z } in &self.unwritten {
            for coordinate in [x, y, z] {
                raw.extend_from_slice(&coordinate.to_le_bytes());
            }
        }
    }

    fn read(raw: &[u8]) -> Option<Self> {
        let mut bytes = Bytes(raw);
        let mut ending = Self {
            complete: bytes.u8()? != 0,
            changed: bytes.u64()?,
            unwritten: Vec::new(),
        };
        while !bytes.is_empty() {
            let [x, y, z] = [bytes.i32()?, bytes.i32()?, bytes.i32()?];
            ending.unwritten.push(SectionPos::new(x, y, z));
        }
        ending.unwritten.sort_unstable_by_key(section_key);
        Some(ending)
    }
}

/// Whether a record holds blocks.
const fn is_of_sections(kind: Kind) -> bool {
    matches!(kind, Kind::Sections | Kind::TrueOld | Kind::TrueNew)
}

/// The order of sections in lists that are searched.
pub(super) const fn section_key(at: &SectionPos) -> (i32, i32, i32) {
    (at.x, at.z, at.y)
}

impl Meaning {
    fn read_names(&mut self, raw: &[u8], tables: &Tables) -> Result<(), HistoryError> {
        let mut bytes = Bytes(raw);
        let damaged = HistoryError::Damaged;
        let (Some(states), Some(biomes)) = (bytes.u32(), bytes.u32()) else {
            return Err(damaged);
        };
        let (_, origin) = self.origins.last().ok_or(HistoryError::Damaged)?;
        for _ in 0..states {
            let name = bytes.text().ok_or(HistoryError::Damaged)?;
            let state = origin.state(name, &tables.states);
            let state = state.ok_or_else(|| HistoryError::UnknownName(name.to_owned()))?;
            self.states.push(state);
        }
        for _ in 0..biomes {
            let name = bytes.text().ok_or(HistoryError::Damaged)?;
            let biome = origin.biome(name, &tables.biomes);
            let biome = biome.ok_or_else(|| HistoryError::UnknownName(name.to_owned()))?;
            self.biomes.push(biome);
        }
        Ok(())
    }
}

impl Contents {
    /// Reads what an edit was, without looking at the rest.
    pub fn read_info(file: &mut impl StoredFile) -> Result<EditInfo, HistoryError> {
        let mut raw = Vec::new();
        let mut records = Records::few(file)?;
        match records.next(|_| true, &mut raw)? {
            Some((
                _,
                Head {
                    kind: Kind::Info, ..
                },
            )) => EditInfo::read(&raw).map(|(info, _)| info),
            _ => None,
        }
        .ok_or(HistoryError::Damaged)
    }

    /// Looks through a whole file and checks every record. The first `intact` bytes have to be in
    /// order; behind them a record that is not whole ends the file, since the server stopped
    /// while writing it. Without tables names are left out.
    pub fn read(
        file: &mut impl StoredFile,
        intact: u64,
        tables: Option<&Tables>,
    ) -> Result<Self, HistoryError> {
        let mut contents = Self::of(Self::read_info(file)?);
        let mut records = Records::new(file)?;
        let wanted = |kind| kind != Kind::Entities && !is_of_sections(kind);
        contents.collect(
            &mut records,
            tables,
            |_, _| true,
            |records, raw| records.next(wanted, raw),
        )?;
        if contents.size < intact {
            return Err(HistoryError::Damaged);
        }
        Ok(contents)
    }

    /// Finds the records of sections in a box without reading the others; entities are left out.
    /// Whether a record is whole turns out when it is read.
    pub fn read_heads(
        file: &mut impl StoredFile,
        within: &BlockBox,
        tables: &Tables,
    ) -> Result<Self, HistoryError> {
        let mut contents = Self::of(Self::read_info(file)?);
        let mut records = Records::few(file)?;
        let wanted = |kind| kind != Kind::Entities && !is_of_sections(kind);
        let (low, high) = (within.min().section(), within.max().section());
        let (low_y, high_y) = (height(low.y), height(high.y));
        let is_inside = |chunk: ChunkPos, [from, to]: [i16; 2]| {
            (low.x..=high.x).contains(&chunk.x)
                && (low.z..=high.z).contains(&chunk.z)
                && from <= high_y
                && low_y <= to
        };
        contents.collect(&mut records, Some(tables), is_inside, |records, raw| {
            records.next_head(wanted, raw)
        })?;
        if let Some(ending) = &mut contents.ending {
            let is_near = |at: &SectionPos| is_inside(at.chunk(), [height(at.y); 2]);
            ending.unwritten.retain(is_near);
            ending.unwritten.shrink_to_fit();
        }
        contents.entities = Vec::new();
        contents.chunks.shrink_to_fit();
        Ok(contents)
    }

    const fn of(info: EditInfo) -> Self {
        Self {
            info,
            meaning: Meaning {
                states: Vec::new(),
                biomes: Vec::new(),
                origins: Vec::new(),
            },
            chunks: Vec::new(),
            corrections: Vec::new(),
            entities: Vec::new(),
            bounds: None,
            ending: None,
            paid: None,
            moves: None,
            changed: 0,
            size: 0,
        }
    }

    /// Takes in what `next` answers, sections only from `wanted` places.
    fn collect<'a, F: StoredFile>(
        &mut self,
        records: &mut Records<'a, F>,
        tables: Option<&Tables>,
        wanted: impl Fn(ChunkPos, [i16; 2]) -> bool,
        next: impl Fn(&mut Records<'a, F>, &mut Vec<u8>) -> io::Result<Option<(Place, Head)>>,
    ) -> Result<(), HistoryError> {
        let mut raw = Vec::new();
        let contents = self;
        while !records.is_at_end() {
            let Some((place, head)) = next(records, &mut raw)? else {
                break;
            };
            let lowest = head.chunk.section(i32::from(head.heights[0]));
            match head.kind {
                kind if is_of_sections(kind) && !wanted(head.chunk, head.heights) => {}
                Kind::Info => {
                    let (_, version) = EditInfo::read(&raw).ok_or(HistoryError::Damaged)?;
                    let origin = match tables {
                        Some(tables) => {
                            let now = tables.states.data_version();
                            Origin::new(version, now, tables.upgrade.as_ref())
                        }
                        None => Origin::new(version, version, None),
                    };
                    contents.meaning.origins.push((place.start, origin));
                }
                Kind::Names => {
                    if let Some(tables) = tables {
                        contents.meaning.read_names(&raw, tables)?;
                    }
                }
                Kind::Sections => {
                    contents.chunks.push((head.chunk, place));
                    contents.changed += u64::from(head.changed);
                    let highest = head.chunk.section(i32::from(head.heights[1]));
                    let bounds = lowest.bounds().union(&highest.bounds());
                    let known = contents.bounds.get_or_insert(bounds);
                    *known = known.union(&bounds);
                }
                Kind::TrueOld | Kind::TrueNew => {
                    contents.corrections.push((lowest, place, head.kind));
                }
                Kind::Entities => contents.entities.push(place),
                Kind::Payment => {
                    contents.paid = Some(Paid::read(&raw).ok_or(HistoryError::Damaged)?);
                }
                Kind::Moves => {
                    let moves = contents.moves.get_or_insert_default();
                    moves.read(head.chunk, &raw).ok_or(HistoryError::Damaged)?;
                }
                Kind::End => {
                    contents.ending = Some(Ending::read(&raw).ok_or(HistoryError::Damaged)?);
                }
            }
        }
        contents.size = records.at();
        // Stable, so the records of a chunk or section stay in the order they were written.
        contents.chunks.sort_by_key(|(at, _)| (at.x, at.z));
        contents.corrections.sort_by_key(|(at, ..)| section_key(at));
        Ok(())
    }
}
