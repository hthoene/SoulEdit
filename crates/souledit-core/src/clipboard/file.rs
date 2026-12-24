//! Clipboards on disk: what does not fit into the memory, and what shall outlive the server.
//!
//! A file only grows. It starts with [`PREFACE`]; then come records of sections, each with a
//! checksum and compressed on its own, in any order. A file that shall be read again after a
//! restart ends with the index: a record with everything about the whole and the names of all
//! states and biomes, records with the places of the sections, and a tail that says where the
//! index begins. Until then a number stands for what it means in this run of the server.

use std::collections::{BTreeSet, VecDeque};
use std::fmt;
use std::io::{self, ErrorKind};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use lz4_flex::block::{
    CompressTable, compress_into_with_table, decompress_into, get_maximum_output_size,
};

use crate::common::biome::BiomeId;
use crate::common::bytes::Bytes;
use crate::common::section::PackedContent;
use crate::common::state::{StateId, StateSet};
use crate::common::storage::{Files, Storage, StoredFile};
use crate::entity;
use crate::upgrade::{Origin, RecordKind};
use crate::world::Entity;

/// The version of the format. Another one is refused.
const VERSION: u16 = 1;
/// What every file starts with.
const PREFACE: [u8; 8] = {
    let [low, high] = VERSION.to_le_bytes();
    [b'S', b'E', b'C', b'L', b'I', b'P', low, high]
};
/// Checksum, length in the file and length of the content of a record.
const HEAD: usize = 12;
/// The place of the index with a checksum.
pub(super) const TAIL: usize = 16;
/// How much is written at once.
const WRITE_AT_ONCE: usize = 128 << 10;
/// Sections that are kept after reading, because a paste needs the same one for several others.
const KEPT: usize = 128;
/// LZ4 cannot make content smaller than this part of it, so a higher claim is damage.
const MAX_RATIO: usize = 255;
/// What the names of the files begin with.
const NAME: &str = "clipboard-";

/// The number of the next file, the same for all folders: two sessions of the same player can
/// overlap.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// A folder for the clipboards of one session. Nobody else may use it.
pub struct Vault {
    files: Box<dyn Files>,
    /// Whether the numbers of the files that are there already count.
    is_known: OnceLock<()>,
    /// Files to be deleted: this can take a while, and they are given up on the world's thread.
    trash: Mutex<Vec<GivenUp>>,
}

/// The name of a file and the file itself, if it is still open.
type GivenUp = (String, Option<Box<dyn StoredFile>>);

/// A file of a clipboard. It is deleted with the last one who uses it, unless somebody
/// [keeps](Self::keep) it.
pub struct ClipFile {
    vault: Arc<Vault>,
    name: String,
    open: Mutex<Open>,
    /// Those read last.
    kept: Mutex<VecDeque<(u64, Arc<PackedContent>)>>,
    /// What the numbers of an earlier run of the server mean now.
    meaning: Option<Meaning>,
}

#[derive(Debug)]
struct Open {
    /// `None` only while it is dropped.
    file: Option<Box<dyn StoredFile>>,
    end: u64,
    used: Used,
    stays: bool,
}

/// The states and biomes whose names a file needs.
#[derive(Clone, Debug, Default)]
pub(super) struct Used {
    pub states: StateSet,
    pub biomes: BTreeSet<u16>,
}

/// States and biomes by their old numbers.
#[derive(Debug)]
pub(super) struct Meaning {
    /// The version of the file.
    pub origin: Origin,
    pub states: Vec<StateId>,
    pub biomes: Vec<BiomeId>,
}

/// Where a record lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub at: u64,
    pub length: u32,
}

/// A file for work on a clipboard, read and written at any place. It is deleted when it is dropped.
pub(crate) struct Swap {
    vault: Arc<Vault>,
    name: String,
    /// `None` only while it is dropped.
    file: Mutex<Option<Box<dyn StoredFile>>>,
    end: u64,
    /// The most bytes it may take.
    most: u64,
}

/// Appends records to a file.
pub(super) struct ClipWriter {
    file: Arc<ClipFile>,
    /// Where the next record comes to lie.
    end: u64,
    /// The most bytes the file may take.
    most: u64,
    used: Used,
    out: Vec<u8>,
    raw: Vec<u8>,
    table: CompressTable,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change is complete before anything can go wrong.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A file that does not hold what was written.
pub(super) fn damaged() -> io::Error {
    io::Error::other("the file of the clipboard is damaged")
}

impl Vault {
    /// The clipboards in a folder.
    pub fn new(folder: impl Storage) -> Arc<Self> {
        Arc::new(Self {
            files: Box::new(folder),
            is_known: OnceLock::new(),
            trash: Mutex::default(),
        })
    }

    /// Deletes all files but one. Those that are there are from an earlier run of the server, or
    /// of somebody who has left. Touches files.
    pub fn clear_but(&self, name: Option<&str>) -> io::Result<()> {
        self.tidy();
        let names = self.files.names()?;
        let left = names.iter().filter(|&other| Some(&**other) != name);
        left.clone().for_each(|name| Self::skip(name));
        left.into_iter()
            .try_for_each(|name| self.files.remove(name))
    }

    /// Whether there are files that nobody uses any more.
    pub fn is_untidy(&self) -> bool {
        !locked(&self.trash).is_empty()
    }

    /// Deletes the files that nobody uses any more. Touches files.
    pub fn tidy(&self) {
        let trash = std::mem::take(&mut *locked(&self.trash));
        for (name, file) in trash {
            drop(file);
            // One that stays is deleted when the session is loaded the next time.
            let _ = self.files.remove(&name);
        }
    }

    /// Never uses the number of a file again.
    fn skip(name: &str) {
        let number = name.strip_prefix(NAME).and_then(|n| n.parse::<u64>().ok());
        if let Some(number) = number.filter(|&number| number < u64::MAX) {
            NEXT.fetch_max(number + 1, Relaxed);
        }
    }

    fn create(&self) -> io::Result<(String, Box<dyn StoredFile>)> {
        self.tidy();
        if self.is_known.get().is_none() {
            self.files.names()?.iter().for_each(|name| Self::skip(name));
            let _ = self.is_known.set(());
        }
        let name = format!("{NAME}{}", NEXT.fetch_add(1, Relaxed));
        let file = self.files.create(&name)?;
        Ok((name, file))
    }

    /// Opens a file that is there and answers its size.
    pub(super) fn open(self: &Arc<Self>, name: &str) -> io::Result<(Box<dyn StoredFile>, u64)> {
        Self::skip(name);
        let mut file = self.files.open(name)?;
        let mut preface = [0; PREFACE.len()];
        let size = file.size()?;
        if size < (PREFACE.len() + TAIL) as u64 {
            return Err(damaged());
        }
        file.read(0, &mut preface)?;
        if preface != PREFACE {
            return Err(damaged());
        }
        Ok((file, size))
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        self.tidy();
    }
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Vault").field(&self.files).finish()
    }
}

impl ClipFile {
    /// A file that is complete, from an earlier run of the server.
    pub(super) fn known(
        vault: &Arc<Vault>,
        name: String,
        (file, end): (Box<dyn StoredFile>, u64),
        meaning: Meaning,
    ) -> Self {
        Self {
            vault: Arc::clone(vault),
            name,
            open: Mutex::new(Open {
                file: Some(file),
                end,
                used: Used::default(),
                stays: true,
            }),
            kept: Mutex::default(),
            meaning: Some(meaning),
        }
    }

    /// Whether it lies in this folder.
    pub(super) fn is_in(&self, vault: &Arc<Vault>) -> bool {
        Arc::ptr_eq(&self.vault, vault)
    }

    /// Its name in the folder.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the file stays when nobody uses it any more.
    pub fn keep(&self, stays: bool) {
        locked(&self.open).stays = stays;
    }

    fn read(&self, place: Place) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; place.length as usize];
        match &mut locked(&self.open).file {
            Some(file) => file.read(place.at, &mut bytes)?,
            None => return Err(ErrorKind::NotFound.into()),
        }
        unpack(&bytes).ok_or_else(damaged)
    }

    /// Reads a section.
    pub(super) fn section(&self, place: Place) -> io::Result<Arc<PackedContent>> {
        let known = {
            let kept = locked(&self.kept);
            let known = kept.iter().find(|kept| kept.0 == place.at);
            known.map(|(_, section)| Arc::clone(section))
        };
        if let Some(section) = known {
            return Ok(section);
        }
        let raw = self.read(place)?;
        let section = match &self.meaning {
            None => PackedContent::read(&raw, (StateId::known, BiomeId::known)),
            Some(Meaning { states, biomes, .. }) => PackedContent::read(
                &raw,
                (
                    |number: u16| match states.get(usize::from(number)) {
                        None => (number == StateId::KEEP.get()).then_some(StateId::KEEP),
                        state => state.copied(),
                    },
                    |number: u16| match biomes.get(usize::from(number)) {
                        None => (number == BiomeId::KEEP.get()).then_some(BiomeId::KEEP),
                        biome => biome.copied(),
                    },
                ),
            ),
        };
        let mut section = section.ok_or_else(damaged)?;
        if let Some(Meaning { origin, .. }) = self.old_meaning() {
            for entity in &mut section.entities {
                let data = entity.data.clone();
                entity.data = origin.now(RecordKind::BlockEntity, data);
            }
        }
        let section = Arc::new(section);
        let mut kept = locked(&self.kept);
        if kept.len() >= KEPT {
            kept.pop_front();
        }
        kept.push_back((place.at, Arc::clone(&section)));
        Ok(section)
    }

    /// What its numbers mean, if its data has to be upgraded.
    fn old_meaning(&self) -> Option<&Meaning> {
        let meaning = self.meaning.as_ref();
        meaning.filter(|meaning| meaning.origin.is_old())
    }

    /// Reads all entities.
    pub(super) fn entities(&self, place: Place) -> io::Result<Vec<Entity>> {
        let raw = self.read(place)?;
        let mut entities = entity::read(&mut Bytes(&raw)).ok_or_else(damaged)?;
        if let Some(Meaning { origin, .. }) = self.old_meaning() {
            for entity in &mut entities {
                entity.data = origin.now(RecordKind::Entity, entity.data.clone());
            }
        }
        Ok(entities)
    }
}

impl Drop for ClipFile {
    fn drop(&mut self) {
        let open = self.open.get_mut().unwrap_or_else(PoisonError::into_inner);
        if !open.stays {
            let gone = (std::mem::take(&mut self.name), open.file.take());
            locked(&self.vault.trash).push(gone);
        }
    }
}

impl fmt::Debug for ClipFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ClipFile").field(&self.name).finish()
    }
}

impl Swap {
    pub fn new(vault: &Arc<Vault>, most: u64) -> io::Result<Self> {
        let (name, file) = vault.create()?;
        Ok(Self {
            vault: Arc::clone(vault),
            name,
            file: Mutex::new(Some(file)),
            end: 0,
            most,
        })
    }

    /// Writes bytes to a place where as many were before, or behind everything else, and answers
    /// the place.
    pub fn write(&mut self, at: Option<u64>, bytes: &[u8]) -> io::Result<u64> {
        let place = at.unwrap_or(self.end);
        let end = self.end.max(place + bytes.len() as u64);
        if end > self.most {
            return Err(ErrorKind::FileTooLarge.into());
        }
        if let Some(file) = &mut *locked(&self.file) {
            file.write(place, bytes)?;
        }
        self.end = end;
        Ok(place)
    }

    /// Reads what was written to a place.
    pub fn read(&self, at: u64, into: &mut [u8]) -> io::Result<()> {
        match &mut *locked(&self.file) {
            Some(file) => file.read(at, into),
            None => Err(ErrorKind::NotFound.into()),
        }
    }
}

impl Drop for Swap {
    fn drop(&mut self) {
        let file = self.file.get_mut().unwrap_or_else(PoisonError::into_inner);
        let gone = (std::mem::take(&mut self.name), file.take());
        locked(&self.vault.trash).push(gone);
    }
}

impl fmt::Debug for Swap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Swap").field(&self.name).finish()
    }
}

impl ClipWriter {
    /// Makes a file that may take at most so many bytes.
    pub fn new(vault: &Arc<Vault>, most: u64) -> io::Result<Self> {
        let (name, file) = vault.create()?;
        let file = ClipFile {
            vault: Arc::clone(vault),
            name,
            open: Mutex::new(Open {
                file: Some(file),
                end: 0,
                used: Used::default(),
                stays: false,
            }),
            kept: Mutex::default(),
            meaning: None,
        };
        let mut writer = Self::go_on(Arc::new(file), most);
        writer.out.extend_from_slice(&PREFACE);
        Ok(writer)
    }

    /// Goes on with a file of this run of the server.
    pub fn go_on(file: Arc<ClipFile>, most: u64) -> Self {
        let (end, used) = {
            let open = locked(&file.open);
            (open.end, open.used.clone())
        };
        Self {
            file,
            end,
            most,
            used,
            out: Vec::new(),
            raw: Vec::new(),
            table: CompressTable::small(),
        }
    }

    /// The states and biomes in the file.
    pub const fn used(&self) -> &Used {
        &self.used
    }

    /// Adds a section.
    pub fn section(&mut self, content: &PackedContent) -> io::Result<Place> {
        let Used { states, biomes } = &mut self.used;
        let state = |state: StateId| {
            states.insert(state);
            state.get()
        };
        let biome = |biome: BiomeId| {
            if biome != BiomeId::KEEP {
                biomes.insert(biome.get());
            }
            biome.get()
        };
        content.write((state, biome), &mut self.raw);
        self.add()
    }

    /// Adds entities.
    pub fn entities(&mut self, entities: &[Entity]) -> io::Result<Place> {
        entity::write(entities, &mut self.raw);
        self.add()
    }

    /// Adds something else.
    pub fn record(&mut self, put: impl FnOnce(&mut Vec<u8>)) -> io::Result<Place> {
        put(&mut self.raw);
        self.add()
    }

    /// Adds the record that `raw` holds.
    fn add(&mut self) -> io::Result<Place> {
        let start = self.out.len();
        let packed = pack(&self.raw, &mut self.out, &mut self.table);
        self.raw.clear();
        packed?;
        let place = Place {
            at: self.end + start as u64,
            length: u32::try_from(self.out.len() - start)
                .map_err(|_| io::Error::from(ErrorKind::FileTooLarge))?,
        };
        if place.at + u64::from(place.length) > self.most {
            return Err(ErrorKind::FileTooLarge.into());
        }
        if self.out.len() >= WRITE_AT_ONCE {
            self.flush()?;
        }
        Ok(place)
    }

    /// Ends the file with a tail that names the start of the index.
    pub fn close(&mut self, index: Place) -> io::Result<()> {
        let mut tail = index.at.to_le_bytes().to_vec();
        tail.extend_from_slice(&index.length.to_le_bytes());
        let sum = crc32fast::hash(&tail);
        self.out.extend_from_slice(&tail);
        self.out.extend_from_slice(&sum.to_le_bytes());
        self.flush()?;
        if let Some(file) = &mut locked(&self.file.open).file {
            file.sync()?;
        }
        self.file.vault.files.sync()
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut open = locked(&self.file.open);
        if let Some(file) = &mut open.file {
            file.write(self.end, &self.out)?;
        }
        self.end += self.out.len() as u64;
        open.end = self.end;
        self.out.clear();
        Ok(())
    }

    /// Writes what is left and answers the file.
    pub fn finish(mut self) -> io::Result<Arc<ClipFile>> {
        self.flush()?;
        locked(&self.file.open).used = self.used;
        Ok(self.file)
    }
}

impl fmt::Debug for ClipWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ClipWriter").field(&self.file).finish()
    }
}

/// Reads where the index begins, from the tail of a file.
pub(super) fn index_of(file: &mut dyn StoredFile, size: u64) -> io::Result<Place> {
    let mut tail = [0; TAIL];
    let at = size.checked_sub(TAIL as u64).ok_or_else(damaged)?;
    file.read(at, &mut tail)?;
    let (place, sum) = tail.split_at(TAIL - 4);
    let read = || {
        let (mut place, mut sum) = (Bytes(place), Bytes(sum));
        let is_whole = sum.u32()? == crc32fast::hash(place.0);
        let place = Place {
            at: place.u64()?,
            length: place.u32()?,
        };
        let end = place.at.checked_add(place.length.into())?;
        (is_whole && end <= at).then_some(place)
    };
    read().ok_or_else(damaged)
}

/// Reads a record of a file that is not in use yet.
pub(super) fn read_at(file: &mut dyn StoredFile, place: Place) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; place.length as usize];
    file.read(place.at, &mut bytes)?;
    unpack(&bytes).ok_or_else(damaged)
}

/// Appends a record with this content.
fn pack(raw: &[u8], out: &mut Vec<u8>, table: &mut CompressTable) -> io::Result<()> {
    let too_long = |_| io::Error::from(ErrorKind::FileTooLarge);
    let start = out.len();
    let content = start + HEAD;
    out.resize(content + get_maximum_output_size(raw.len()), 0);
    let packed =
        compress_into_with_table(raw, &mut out[content..], table).map_err(io::Error::other)?;
    out.truncate(content + packed);
    let packed = u32::try_from(packed).map_err(too_long)?;
    let length = u32::try_from(raw.len()).map_err(too_long)?;
    out[start + 4..start + 8].copy_from_slice(&packed.to_le_bytes());
    out[start + 8..content].copy_from_slice(&length.to_le_bytes());
    let sum = crc32fast::hash(&out[start + 4..]);
    out[start..start + 4].copy_from_slice(&sum.to_le_bytes());
    Ok(())
}

/// Checks a record and answers its content.
fn unpack(record: &[u8]) -> Option<Vec<u8>> {
    let sum = crc32fast::hash(record.get(4..)?);
    let mut bytes = Bytes(record);
    if bytes.u32()? != sum || bytes.u32()? as usize != record.len().checked_sub(HEAD)? {
        return None;
    }
    let length = bytes.u32()? as usize;
    if length > bytes.0.len().saturating_mul(MAX_RATIO) {
        return None;
    }
    let mut raw = vec![0; length];
    let unpacked = decompress_into(bytes.0, &mut raw).ok()?;
    (unpacked == raw.len()).then_some(raw)
}
