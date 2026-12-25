//! Region files: 32 × 32 chunks in one file, in the game's own form (`.mca`) or in that of
//! Soulshale (`.swr`, before `.vwr`).

use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::sync::{Mutex, PoisonError};

use flate2::read::{GzDecoder, ZlibDecoder};
use ruzstd::decoding::StreamingDecoder;
use twox_hash::XxHash3_64;

use super::archive::Piece;
use super::{MOST_RECORD, damaged};
use crate::common::pos::ChunkPos;

const CHUNKS: usize = 1024;
const SECTOR: u64 = 4096;

/// How Soulshale's files ended up to 0.1.0-beta.39. Only their names change when it renames them.
pub const OLD_EXTENSION: &str = "vwr";
/// What Soulshale's files begin with, now and up to 0.1.0-beta.39.
const MAGIC: [&[u8]; 2] = [b"SWR\x01", b"VWR\x01"];

/// The form of a region file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// That of the game.
    Anvil,
    /// That of Soulshale.
    Own,
}

impl Form {
    /// That of the files with this ending.
    pub fn of(extension: &str) -> Option<Self> {
        match extension {
            "mca" => Some(Self::Anvil),
            "swr" | OLD_EXTENSION => Some(Self::Own),
            _ => None,
        }
    }
}

/// An open region file.
#[derive(Debug)]
pub struct Region {
    pub form: Form,
    file: Mutex<File>,
    /// Where it begins in the file.
    start: u64,
    /// Where it ends in it.
    end: u64,
    entries: Vec<Entry>,
}

/// Where a chunk lies, counted from the start; a length of 0 for none.
#[derive(Clone, Copy, Debug, Default)]
struct Entry {
    at: u64,
    length: u32,
    checksum: u32,
}

/// The content of a chunk in a region file.
#[derive(Debug)]
pub enum Stored {
    /// Unpacked.
    Here(Vec<u8>),
    /// It lies in a file of its own, packed like this.
    Outside(Packed),
}

/// How the game has packed a chunk.
#[derive(Clone, Copy, Debug)]
pub struct Packed(u8);

/// The place of a chunk in its region file.
fn slot(at: ChunkPos) -> usize {
    #[allow(clippy::cast_sign_loss, reason = "both are from 0 to 31")]
    let slot = ((at.z & 31) << 5 | (at.x & 31)) as usize;
    slot
}

impl Region {
    /// Opens one that is not packed.
    pub fn open(piece: &Piece, form: Form) -> io::Result<Self> {
        let (mut file, start) = piece.open()?;
        let size = file.metadata()?.len();
        let end = start.checked_add(piece.length).filter(|&end| end <= size);
        let end = end.ok_or(ErrorKind::UnexpectedEof)?;
        file.seek(SeekFrom::Start(start))?;
        let mut head = file.by_ref().take(piece.length);
        let entries = match form {
            // The game leaves an empty file where it was about to write the first chunk.
            Form::Anvil if piece.length == 0 => vec![Entry::default(); CHUNKS],
            Form::Anvil => anvil_entries(&mut head)?,
            Form::Own => own_entries(&mut head)?,
        };
        Ok(Self {
            form,
            file: Mutex::new(file),
            start,
            end,
            entries,
        })
    }

    /// What is stored of a chunk; `None` if nothing is.
    pub fn read(&self, at: ChunkPos) -> io::Result<Option<Stored>> {
        let entry = self.entries.get(slot(at)).filter(|entry| entry.length > 0);
        let Some(entry) = entry else {
            return Ok(None);
        };
        match self.form {
            Form::Own => {
                let record = self.bytes(entry.at, u64::from(entry.length))?;
                #[allow(clippy::cast_possible_truncation, reason = "takes the lower half")]
                let checksum = XxHash3_64::oneshot(&record) as u32;
                if checksum != entry.checksum {
                    return Err(damaged());
                }
                unzstd(&record).map(|bytes| Some(Stored::Here(bytes)))
            }
            Form::Anvil => {
                let head = self.bytes(entry.at, 5)?;
                let [a, b, c, d, packing] = head[..] else {
                    return Err(damaged());
                };
                let length = u64::from(u32::from_be_bytes([a, b, c, d]));
                let is_outside = packing & 128 != 0;
                let packing = Packed(packing & 127);
                if is_outside {
                    return Ok(Some(Stored::Outside(packing)));
                }
                if length == 0 || length + 4 > u64::from(entry.length) {
                    return Err(damaged());
                }
                let record = self.bytes(entry.at + 5, length - 1)?;
                packing
                    .unpack(&record)
                    .map(|bytes| Some(Stored::Here(bytes)))
            }
        }
    }

    fn bytes(&self, at: u64, length: u64) -> io::Result<Vec<u8>> {
        let from = self.start.checked_add(at).ok_or_else(damaged)?;
        let is_inside = from.checked_add(length).is_some_and(|end| end <= self.end);
        if !is_inside {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        let mut bytes = vec![0; usize::try_from(length).map_err(|_| damaged())?];
        // Each read says where it begins.
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        file.seek(SeekFrom::Start(from))?;
        file.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

fn anvil_entries(head: &mut impl Read) -> io::Result<Vec<Entry>> {
    let mut places = [0; CHUNKS * 4];
    head.read_exact(&mut places)?;
    let entries = places.as_chunks::<4>().0.iter().map(|&[a, b, c, count]| {
        let at = u64::from(u32::from_be_bytes([0, a, b, c])) * SECTOR;
        // The first two sectors are the head.
        let is_there = at >= 2 * SECTOR && count > 0;
        Entry {
            at,
            length: if is_there { u32::from(count) << 12 } else { 0 },
            checksum: 0,
        }
    });
    Ok(entries.collect())
}

/// The form, as Soulshale documents it: a head of 4 KiB with a magic number and the version, then two
/// copies of the list, each with a count that goes up with every change and a checksum. The newer one
/// that is whole counts. Every chunk has a checksum of its own.
fn own_entries(head: &mut impl Read) -> io::Result<Vec<Entry>> {
    const ENTRY: usize = 24;
    const BEFORE: usize = 16;
    const LIST: usize = BEFORE + CHUNKS * ENTRY;
    const SPACE: usize = LIST.next_multiple_of(256);
    let mut bytes = Vec::new();
    head.take(SECTOR + 2 * SPACE as u64)
        .read_to_end(&mut bytes)?;
    let version = bytes.get(4..8).ok_or(ErrorKind::UnexpectedEof)?;
    if !MAGIC.iter().any(|magic| bytes.starts_with(magic)) {
        return Err(damaged());
    }
    if version != 1_u32.to_le_bytes() {
        return Err(ErrorKind::Unsupported.into());
    }
    let lists = bytes.get(4096..).unwrap_or_default().chunks(SPACE);
    let whole = lists.filter_map(|list| {
        let list = list.get(..LIST)?;
        let count = u64::from_le_bytes(*list.first_chunk()?);
        let checksum = u32::from_le_bytes(*list[8..].first_chunk()?);
        #[allow(clippy::cast_possible_truncation, reason = "takes the lower half")]
        let found = XxHash3_64::oneshot_with_seed(count, &list[BEFORE..]) as u32;
        (count > 0 && checksum == found).then_some((count, &list[BEFORE..]))
    });
    let (_, list) = whole.max_by_key(|&(count, _)| count).ok_or_else(damaged)?;
    let entries = list.as_chunks::<ENTRY>().0.iter().map(|entry| {
        let [a, b, c, d, e, f, rest @ ..] = *entry;
        let number = |at: usize| {
            let bytes = rest[at..].first_chunk().copied();
            bytes.map_or(0, u32::from_le_bytes)
        };
        let at = u64::from_le_bytes([a, b, c, d, e, f, 0, 0]);
        Entry {
            at,
            length: if at == 0 { 0 } else { number(0) },
            checksum: number(12),
        }
    });
    Ok(entries.collect())
}

/// All that comes out of a source, if that is not too much.
fn all_of(source: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    source
        .take(MOST_RECORD as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MOST_RECORD {
        return Err(damaged());
    }
    Ok(bytes)
}

pub fn unzstd(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let source = StreamingDecoder::new(bytes).map_err(|_| damaged())?;
    all_of(source).map_err(|_| damaged())
}

impl Packed {
    pub fn unpack(self, bytes: &[u8]) -> io::Result<Vec<u8>> {
        let unpacked = match self.0 {
            1 => all_of(GzDecoder::new(bytes)),
            2 => all_of(ZlibDecoder::new(bytes)),
            3 => all_of(bytes),
            4 => unlz4(bytes),
            _ => return Err(ErrorKind::Unsupported.into()),
        };
        unpacked.map_err(|_| damaged())
    }
}

/// Blocks as the Java library `lz4-java` writes them: each with a mark, how it is packed, both lengths
/// and a checksum; the last one is empty.
fn unlz4(mut bytes: &[u8]) -> io::Result<Vec<u8>> {
    const HEAD: usize = 21;
    let mut out = Vec::new();
    loop {
        let (head, rest) = bytes.split_first_chunk::<HEAD>().ok_or_else(damaged)?;
        let number = |at: usize| {
            let bytes = head[at..].first_chunk().copied().map(u32::from_le_bytes);
            bytes.and_then(|number| usize::try_from(number).ok())
        };
        let (packed, length) = number(9).zip(number(13)).ok_or_else(damaged)?;
        if !head.starts_with(b"LZ4Block") {
            return Err(damaged());
        }
        if length == 0 {
            return Ok(out);
        }
        let (block, rest) = rest.split_at_checked(packed).ok_or_else(damaged)?;
        let start = out.len();
        // Such a block has at most 32 MiB.
        if length > 1 << 25 || start + length > MOST_RECORD {
            return Err(damaged());
        }
        match head[8] >> 4 {
            1 if packed == length => out.extend_from_slice(block),
            2 => {
                out.resize(start + length, 0);
                let into = &mut out[start..];
                let written = lz4_flex::block::decompress_into(block, into);
                if written.ok() != Some(length) {
                    return Err(damaged());
                }
            }
            _ => return Err(damaged()),
        }
        bytes = rest;
    }
}
