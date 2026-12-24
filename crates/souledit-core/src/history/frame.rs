//! The records of a history file: each with its length and a checksum, compressed on its own.
//!
//! A file starts with [`PREFACE`]; then come records of a head of [`HEAD`] bytes and the
//! compressed content. The head says which chunk it is about, so that finding a chunk again needs
//! no decompression.

use std::io;

use lz4_flex::block::{
    CompressTable, compress_into_with_table, decompress_into, get_maximum_output_size,
};

use super::HistoryError;
use crate::common::bytes::Bytes;
use crate::common::pos::ChunkPos;
use crate::common::storage::StoredFile;

/// The version of the format. Another one is refused.
const VERSION: u16 = 1;
/// What every file starts with.
pub(super) const PREFACE: [u8; 8] = {
    let [low, high] = VERSION.to_le_bytes();
    [b'S', b'E', b'H', b'I', b'S', b'T', low, high]
};
/// The length of a record's head.
pub(super) const HEAD: usize = 32;
/// How much is read at once when a whole file is looked through.
const READ_AHEAD: usize = 256 << 10;
/// The same for a few records or only their heads.
const LITTLE_AHEAD: usize = 4 << 10;
/// LZ4 cannot make content smaller than this part of it, so a higher claim is damage.
const MAX_RATIO: u64 = 255;

/// What a record holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// What is known about the edit; always the first.
    Info = 1,
    /// Names of block states and biomes for the numbers in later records.
    Names = 2,
    /// Sections of a chunk, old and new.
    Sections = 3,
    /// What a section really held where the first record says otherwise: in place of the old
    /// content.
    TrueOld = 4,
    /// The same in place of the new content.
    TrueNew = 5,
    /// Entities added and removed.
    Entities = 6,
    /// The edit is over.
    End = 7,
    /// How it was paid. The last one counts.
    Payment = 8,
    /// Sections in which the edit is taken back or repeated.
    Moves = 9,
}

/// The head of a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Head {
    pub kind: Kind,
    /// The chunk it is about, 0 0 for none.
    pub chunk: ChunkPos,
    /// The lowest and the highest section in it.
    pub heights: [i16; 2],
    /// How many blocks change.
    pub changed: u32,
    /// The length of the content in the file.
    pub packed: u32,
    /// The length of the content.
    pub raw: u32,
}

impl Head {
    pub const fn new(kind: Kind) -> Self {
        Self {
            kind,
            chunk: ChunkPos::new(0, 0),
            heights: [0; 2],
            changed: 0,
            packed: 0,
            raw: 0,
        }
    }

    pub const fn length(&self) -> u64 {
        HEAD as u64 + self.packed as u64
    }

    fn write(&self, into: &mut [u8; HEAD]) {
        let mut out = into.as_mut_slice();
        let mut put = |bytes: &[u8]| {
            if let Some((front, rest)) = std::mem::take(&mut out).split_at_mut_checked(bytes.len())
            {
                front.copy_from_slice(bytes);
                out = rest;
            }
        };
        put(&[0; 4]);
        put(&self.packed.to_le_bytes());
        put(&self.raw.to_le_bytes());
        put(&(self.kind as u16).to_le_bytes());
        put(&self.heights[0].to_le_bytes());
        put(&self.heights[1].to_le_bytes());
        put(&[0; 2]);
        put(&self.chunk.x.to_le_bytes());
        put(&self.chunk.z.to_le_bytes());
        put(&self.changed.to_le_bytes());
    }

    /// Reads a head; the checksum comes on top.
    fn read(bytes: &[u8; HEAD]) -> Option<(u32, Self)> {
        let mut bytes = Bytes(bytes);
        let sum = bytes.u32()?;
        let packed = bytes.u32()?;
        let raw = bytes.u32()?;
        let kind = match bytes.u16()? {
            1 => Kind::Info,
            2 => Kind::Names,
            3 => Kind::Sections,
            4 => Kind::TrueOld,
            5 => Kind::TrueNew,
            6 => Kind::Entities,
            7 => Kind::End,
            8 => Kind::Payment,
            9 => Kind::Moves,
            _ => return None,
        };
        let mut height = || bytes.array().map(i16::from_le_bytes);
        let heights = [height()?, height()?];
        bytes.u16()?;
        let head = Self {
            kind,
            chunk: ChunkPos::new(bytes.i32()?, bytes.i32()?),
            heights,
            changed: bytes.u32()?,
            packed,
            raw,
        };
        (u64::from(raw) <= u64::from(packed) * MAX_RATIO).then_some((sum, head))
    }
}

/// Compresses records, with buffers for reuse.
pub(super) struct Packer {
    table: CompressTable,
}

impl std::fmt::Debug for Packer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Packer")
    }
}

impl Packer {
    pub fn new() -> Self {
        Self {
            table: CompressTable::small(),
        }
    }

    /// Appends a record with this content to `out`.
    pub fn pack(&mut self, mut head: Head, raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
        let too_long = |_| io::Error::from(io::ErrorKind::FileTooLarge);
        head.raw = u32::try_from(raw.len()).map_err(too_long)?;
        let start = out.len();
        out.resize(start + HEAD + get_maximum_output_size(raw.len()), 0);
        let packed = compress_into_with_table(raw, &mut out[start + HEAD..], &mut self.table)
            .map_err(io::Error::other)?;
        out.truncate(start + HEAD + packed);
        head.packed = u32::try_from(packed).map_err(too_long)?;
        if let Some(front) = out[start..].first_chunk_mut() {
            head.write(front);
        }
        let sum = crc32fast::hash(&out[start + 4..]);
        out[start..start + 4].copy_from_slice(&sum.to_le_bytes());
        Ok(())
    }
}

/// Checks a record and answers its head, with its compressed content behind it.
fn check(record: &[u8]) -> Option<(Head, &[u8])> {
    let (front, packed) = record.split_first_chunk()?;
    let (sum, head) = Head::read(front)?;
    (sum == crc32fast::hash(&record[4..])).then_some((head, packed))
}

/// Unpacks content into `raw`, whose old content is lost.
fn unpack(head: &Head, packed: &[u8], raw: &mut Vec<u8>) -> Option<()> {
    raw.clear();
    raw.resize(usize::try_from(head.raw).ok()?, 0);
    let length = decompress_into(packed, raw).ok()?;
    (length == raw.len()).then_some(())
}

/// Reads the record at a place that [`Records`] has found, in two steps, so that the file is
/// needed only for the first.
#[derive(Debug, Default)]
pub(super) struct Record {
    bytes: Vec<u8>,
    /// The content.
    pub raw: Vec<u8>,
}

impl Record {
    pub fn load(&mut self, file: &mut impl StoredFile, at: Place) -> io::Result<()> {
        self.bytes.clear();
        self.bytes.resize(at.length as usize, 0);
        file.read(at.start, &mut self.bytes)
    }

    pub fn unpack(&mut self) -> Result<(), HistoryError> {
        check(&self.bytes)
            .and_then(|(head, packed)| unpack(&head, packed, &mut self.raw))
            .ok_or(HistoryError::Damaged)
    }
}

/// Where a record lies in its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Place {
    pub start: u64,
    pub length: u32,
    /// The lowest and the highest section in it.
    pub heights: [i16; 2],
}

/// Goes through all records of a file from the front.
#[derive(Debug)]
pub(super) struct Records<'a, F> {
    file: &'a mut F,
    size: u64,
    buffer: Vec<u8>,
    /// Where the buffer starts in the file, and how much of it is used up.
    start: u64,
    used: usize,
    ahead: usize,
}

impl<'a, F: StoredFile> Records<'a, F> {
    /// To look through the whole file. Fails if it is none of ours.
    pub fn new(file: &'a mut F) -> Result<Self, HistoryError> {
        Self::reading(file, READ_AHEAD)
    }

    /// The same for [heads](Self::next_head) or the first records.
    pub fn few(file: &'a mut F) -> Result<Self, HistoryError> {
        Self::reading(file, LITTLE_AHEAD)
    }

    fn reading(file: &'a mut F, ahead: usize) -> Result<Self, HistoryError> {
        let mut records = Self {
            ahead,
            size: file.size()?,
            file,
            buffer: Vec::new(),
            start: 0,
            used: 0,
        };
        let preface = records.peek(PREFACE.len())?;
        if preface != Some(&PREFACE) {
            // The same start with another number is a file of another version.
            let ours = preface.is_some_and(|start| start[..6] == PREFACE[..6]);
            return Err(if ours {
                HistoryError::OtherFormat
            } else {
                HistoryError::Damaged
            });
        }
        records.used += PREFACE.len();
        Ok(records)
    }

    /// Where the next record starts.
    pub const fn at(&self) -> u64 {
        self.start + self.used as u64
    }

    pub const fn is_at_end(&self) -> bool {
        self.at() >= self.size
    }

    /// The next bytes, `None` if the file ends before.
    fn peek(&mut self, count: usize) -> io::Result<Option<&[u8]>> {
        if self.size.saturating_sub(self.at()) < count as u64 {
            return Ok(None);
        }
        if self.buffer.len() - self.used < count {
            self.start += self.used as u64;
            self.buffer.drain(..self.used);
            self.used = 0;
            let from = self.buffer.len();
            let left = usize::try_from(self.size - self.start).unwrap_or(usize::MAX);
            self.buffer.resize(count.max(self.ahead).min(left), 0);
            self.file
                .read(self.start + from as u64, &mut self.buffer[from..])?;
        }
        Ok(self.buffer.get(self.used..self.used + count))
    }

    /// The next record, with its content in `raw` for the kinds that `wanted` names. `None` if
    /// there is no whole and undamaged one; then [`at`](Self::at) stays where it is.
    pub fn next(
        &mut self,
        wanted: impl Fn(Kind) -> bool,
        raw: &mut Vec<u8>,
    ) -> io::Result<Option<(Place, Head)>> {
        let start = self.at();
        let head = self.peek(HEAD)?.and_then(<[u8]>::first_chunk);
        let Some((_, head)) = head.and_then(Head::read) else {
            return Ok(None);
        };
        let Ok(length) = u32::try_from(head.length()) else {
            return Ok(None);
        };
        let Some((head, packed)) = self.peek(length as usize)?.and_then(check) else {
            return Ok(None);
        };
        if wanted(head.kind) && unpack(&head, packed, raw).is_none() {
            return Ok(None);
        }
        self.used += length as usize;
        let place = Place {
            start,
            length,
            heights: head.heights,
        };
        Ok(Some((place, head)))
    }

    /// As [`next`](Self::next), but passes over the content of all other kinds without reading it.
    /// Nobody has checked these: whoever [loads](Record::load) them finds out whether they are whole.
    pub fn next_head(
        &mut self,
        wanted: impl Fn(Kind) -> bool,
        raw: &mut Vec<u8>,
    ) -> io::Result<Option<(Place, Head)>> {
        let start = self.at();
        let head = self.peek(HEAD)?.and_then(<[u8]>::first_chunk);
        let Some((_, head)) = head.and_then(Head::read) else {
            return Ok(None);
        };
        if wanted(head.kind) {
            return self.next(wanted, raw);
        }
        let Ok(length) = u32::try_from(head.length()) else {
            return Ok(None);
        };
        if self.size - start < u64::from(length) {
            return Ok(None);
        }
        if self.buffer.len() - self.used >= length as usize {
            self.used += length as usize;
        } else {
            self.buffer.clear();
            self.start = start + u64::from(length);
            self.used = 0;
        }
        let place = Place {
            start,
            length,
            heights: head.heights,
        };
        Ok(Some((place, head)))
    }
}
