//! What lies where in an archive, and unpacking it in small pieces.

use std::fmt::{self, Debug};
use std::fs::{File, ReadDir};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use flate2::read::{DeflateDecoder, MultiGzDecoder};
use ruzstd::decoding::StreamingDecoder;

use super::damaged;

/// The list of files in a zip file may be that long.
const MOST_LIST: u64 = 256 << 20;
/// A line of a manifest or a name in a tar file may be that long.
const MOST_NAME: u64 = 1 << 16;
/// As much is unpacked in one step.
const PIECE: usize = 1 << 17;
const TAR_BLOCK: usize = 512;

/// How some bytes are packed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Packing {
    Plain,
    Deflate,
    Gzip,
    Zstd,
}

/// Where the content of a file lies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// The file that holds it.
    pub file: PathBuf,
    /// Where it begins there.
    pub at: Start,
    /// How long it is there.
    pub length: u64,
    pub packing: Packing,
}

/// Where a piece begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    At(u64),
    /// Behind the header of a file in a zip file, which begins here.
    BehindHeader(u64),
}

impl Piece {
    /// All of a file.
    pub fn whole(file: PathBuf, packing: Packing) -> io::Result<Self> {
        Ok(Self {
            length: file.metadata()?.len(),
            file,
            at: Start::At(0),
            packing,
        })
    }

    /// Opens the file and answers where the piece begins in it.
    pub fn open(&self) -> io::Result<(File, u64)> {
        let mut file = File::open(&self.file)?;
        let at = match self.at {
            Start::At(at) => at,
            Start::BehindHeader(at) => {
                let mut head = [0; 30];
                file.seek(SeekFrom::Start(at))?;
                file.read_exact(&mut head)?;
                if head[..4] != *b"PK\x03\x04" {
                    return Err(damaged());
                }
                at + 30 + u64::from(short(&head, 26)) + u64::from(short(&head, 28))
            }
        };
        Ok((file, at))
    }

    /// The content, unpacked while it is read.
    pub fn read(&self) -> io::Result<Box<dyn Read + Send + Sync>> {
        let (mut file, at) = self.open()?;
        file.seek(SeekFrom::Start(at))?;
        unpacked(BufReader::new(file.take(self.length)), self.packing)
    }
}

/// What comes out of a source that is packed.
pub fn unpacked(
    source: impl BufRead + Send + Sync + 'static,
    packing: Packing,
) -> io::Result<Box<dyn Read + Send + Sync>> {
    Ok(match packing {
        Packing::Plain => Box::new(source),
        Packing::Deflate => Box::new(DeflateDecoder::new(source)),
        Packing::Gzip => Box::new(MultiGzDecoder::new(source)),
        Packing::Zstd => Box::new(StreamingDecoder::new(source).map_err(|_| damaged())?),
    })
}

fn short(bytes: &[u8], at: usize) -> u16 {
    let bytes = bytes.get(at..).and_then(<[u8]>::first_chunk);
    bytes.copied().map_or(0, u16::from_le_bytes)
}

fn int(bytes: &[u8], at: usize) -> u32 {
    let bytes = bytes.get(at..).and_then(<[u8]>::first_chunk);
    bytes.copied().map_or(0, u32::from_le_bytes)
}

fn long(bytes: &[u8], at: usize) -> u64 {
    let bytes = bytes.get(at..).and_then(<[u8]>::first_chunk);
    bytes.copied().map_or(0, u64::from_le_bytes)
}

/// The files of an archive, one after another.
#[derive(Debug)]
pub enum Listing {
    Folder(Folder),
    Zip(Zip),
    Tar(Tar),
    Manifest(Manifest),
}

impl Listing {
    /// The next file with its path; `None` behind the last one.
    pub fn next(&mut self) -> io::Result<Option<(String, Piece)>> {
        match self {
            Self::Folder(folder) => folder.next(),
            Self::Zip(zip) => zip.next(),
            Self::Tar(tar) => tar.next(),
            Self::Manifest(manifest) => manifest.next(),
        }
    }
}

/// The files in some folders of a copy that is not packed.
#[derive(Debug)]
pub struct Folder {
    root: PathBuf,
    /// The folders still to go through, seen from the root.
    waiting: Vec<String>,
    current: Option<(String, ReadDir)>,
}

impl Folder {
    pub const fn new(root: PathBuf, folders: Vec<String>) -> Self {
        Self {
            root,
            waiting: folders,
            current: None,
        }
    }

    fn next(&mut self) -> io::Result<Option<(String, Piece)>> {
        loop {
            let Some((folder, files)) = &mut self.current else {
                let Some(folder) = self.waiting.pop() else {
                    return Ok(None);
                };
                match self.root.join(&folder).read_dir() {
                    Ok(files) => self.current = Some((folder, files)),
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
                continue;
            };
            let Some(file) = files.next() else {
                self.current = None;
                continue;
            };
            let file = file?;
            let path = format!("{folder}/{}", file.file_name().to_string_lossy());
            let piece = Piece::whole(file.path(), Packing::Plain)?;
            return Ok(Some((cleaned(&path), piece)));
        }
    }
}

/// A path with `/` between its parts and nothing before the first one.
fn cleaned(path: &str) -> String {
    let path = path.replace('\\', "/");
    let path = path.trim_start_matches("./").trim_start_matches('/');
    path.to_owned()
}

/// The list at the end of a zip file.
#[derive(Debug)]
pub struct Zip {
    path: PathBuf,
    list: Vec<u8>,
    at: usize,
}

impl Zip {
    pub fn open(path: &Path) -> io::Result<Self> {
        const END: usize = 22;
        const LOCATOR: usize = 20;
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        // Behind the last record there is only a comment of at most 64 KiB.
        let length = size.min((END + LOCATOR + usize::from(u16::MAX)) as u64);
        let mut tail = vec![0; usize::try_from(length).unwrap_or(0)];
        file.seek(SeekFrom::Start(size - length))?;
        file.read_exact(&mut tail)?;
        let last = tail.len().checked_sub(END).ok_or_else(damaged)?;
        let end = (0..=last).rev().find(|&at| {
            tail[at..].starts_with(b"PK\x05\x06")
                && at + END + usize::from(short(&tail, at + 20)) <= tail.len()
        });
        let end = end.ok_or_else(damaged)?;
        let mut length = u64::from(int(&tail, end + 12));
        let mut at = u64::from(int(&tail, end + 16));
        let locator = end.checked_sub(LOCATOR).map(|at| &tail[at..end]);
        if let Some(locator) = locator.filter(|bytes| bytes.starts_with(b"PK\x06\x07")) {
            let mut large = [0; 56];
            file.seek(SeekFrom::Start(long(locator, 8)))?;
            file.read_exact(&mut large)?;
            if !large.starts_with(b"PK\x06\x06") {
                return Err(damaged());
            }
            (length, at) = (long(&large, 40), long(&large, 48));
        }
        if length > MOST_LIST || at.checked_add(length).is_none_or(|end| end > size) {
            return Err(damaged());
        }
        let mut list = vec![0; usize::try_from(length).map_err(|_| damaged())?];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut list)?;
        Ok(Self {
            path: path.to_owned(),
            list,
            at: 0,
        })
    }

    fn next(&mut self) -> io::Result<Option<(String, Piece)>> {
        const HEAD: usize = 46;
        loop {
            let entry = self.list.get(self.at..).unwrap_or_default();
            if entry.is_empty() {
                return Ok(None);
            }
            if entry.len() < HEAD || !entry.starts_with(b"PK\x01\x02") {
                return Err(damaged());
            }
            let [name, extra, comment] = [28, 30, 32].map(|at| usize::from(short(entry, at)));
            let rest = entry.get(HEAD..HEAD + name + extra).ok_or_else(damaged)?;
            let (name, extra) = rest.split_at(name);
            let name = cleaned(&String::from_utf8_lossy(name));
            let mut length = u64::from(int(entry, 20));
            let mut at = u64::from(int(entry, 42));
            if let Some(large) = large_numbers(extra) {
                // Only what has no room in the entry stands there, in this order.
                let mut from = 8 * usize::from(int(entry, 24) == u32::MAX);
                for number in [&mut length, &mut at] {
                    if *number == u64::from(u32::MAX) {
                        *number = long(large, from);
                        from += 8;
                    }
                }
            }
            let (flags, method) = (short(entry, 8), short(entry, 10));
            self.at += HEAD + rest.len() + comment;
            if name.ends_with('/') {
                continue;
            }
            let packing = match method {
                _ if flags & 1 != 0 => None,
                0 => Some(Packing::Plain),
                8 => Some(Packing::Deflate),
                93 => Some(Packing::Zstd),
                _ => None,
            };
            let piece = Piece {
                file: self.path.clone(),
                at: Start::BehindHeader(at),
                length,
                packing: packing.ok_or(ErrorKind::Unsupported)?,
            };
            return Ok(Some((name, piece)));
        }
    }
}

/// The numbers of a file in a zip file that need 64 bits.
fn large_numbers(mut extra: &[u8]) -> Option<&[u8]> {
    while extra.len() >= 4 {
        let (kind, length) = (short(extra, 0), usize::from(short(extra, 2)));
        let content = extra.get(4..4 + length)?;
        if kind == 1 {
            return Some(content);
        }
        extra = &extra[4 + length..];
    }
    None
}

/// The headers of a tar file that is not packed.
#[derive(Debug)]
pub struct Tar {
    path: PathBuf,
    file: File,
    at: u64,
}

/// The header of a file in a tar file.
struct TarHead {
    name: String,
    length: u64,
    /// The length with what fills the last block.
    space: u64,
    is_file: bool,
}

impl TarHead {
    /// Reads the next header with all that belongs to it; `None` at the end. Answers how many bytes
    /// were read too.
    fn read(source: &mut dyn Read) -> io::Result<Option<(Self, u64)>> {
        let mut read = 0;
        let (mut long_name, mut long_length) = (None, None);
        loop {
            let mut head = [0; TAR_BLOCK];
            match source.read_exact(&mut head) {
                // Some leave out the empty blocks at the end.
                Err(error) if error.kind() == ErrorKind::UnexpectedEof && read == 0 => {
                    return Ok(None);
                }
                result => result?,
            }
            read += TAR_BLOCK as u64;
            if head == [0; TAR_BLOCK] {
                return Ok(None);
            }
            check_tar(&head)?;
            let length = tar_number(&head[124..136])?;
            let kind = head[156];
            if matches!(kind, b'L' | b'x' | b'g' | b'K') {
                if length > MOST_NAME * 16 {
                    return Err(damaged());
                }
                let mut text = Vec::new();
                let space = length.next_multiple_of(TAR_BLOCK as u64);
                (&mut *source).take(space).read_to_end(&mut text)?;
                if text.len() as u64 != space {
                    return Err(ErrorKind::UnexpectedEof.into());
                }
                read += space;
                text.truncate(usize::try_from(length).unwrap_or(0));
                match kind {
                    b'L' => long_name = Some(tar_text(&text)),
                    b'x' => {
                        let (name, length) = pax(&text);
                        (long_name, long_length) = (name.or(long_name), length.or(long_length));
                    }
                    _ => {}
                }
                continue;
            }
            let name = long_name.unwrap_or_else(|| {
                let (name, before) = (tar_text(&head[..100]), tar_text(&head[345..500]));
                if before.is_empty() || !head[257..].starts_with(b"ustar\0") {
                    name
                } else {
                    format!("{before}/{name}")
                }
            });
            let length = long_length.unwrap_or(length);
            let space = length.checked_next_multiple_of(TAR_BLOCK as u64);
            let head = Self {
                name: cleaned(&name),
                length,
                space: space.ok_or_else(damaged)?,
                is_file: matches!(kind, b'0' | 0 | b'7'),
            };
            return Ok(Some((head, read)));
        }
    }
}

/// Fails if the header is none.
fn check_tar(head: &[u8; TAR_BLOCK]) -> io::Result<()> {
    let sum = (0..).zip(head).map(|(at, &byte)| {
        // The sum is made with blanks in its own place.
        let counts = if (148..156).contains(&at) { b' ' } else { byte };
        u64::from(counts)
    });
    if sum.sum::<u64>() == tar_number(&head[148..156])? {
        Ok(())
    } else {
        Err(damaged())
    }
}

fn tar_text(bytes: &[u8]) -> String {
    let text = bytes.split(|&byte| byte == 0).next().unwrap_or_default();
    String::from_utf8_lossy(text).into_owned()
}

/// A number in octal digits or, for large ones, in binary form.
fn tar_number(bytes: &[u8]) -> io::Result<u64> {
    if let [0x80, rest @ ..] = bytes {
        let (high, low) = rest.split_last_chunk::<8>().ok_or_else(damaged)?;
        let fits = high.iter().all(|&byte| byte == 0);
        return fits.then(|| u64::from_be_bytes(*low)).ok_or_else(damaged);
    }
    let text = tar_text(bytes);
    match text.trim() {
        "" => Ok(0),
        digits => u64::from_str_radix(digits, 8).map_err(|_| damaged()),
    }
}

/// The path and the length that stand in lines such as `30 path=world/region/r.0.0.mca`.
fn pax(text: &[u8]) -> (Option<String>, Option<u64>) {
    let text = String::from_utf8_lossy(text);
    let (mut path, mut length) = (None, None);
    for line in text.lines() {
        let entry = line
            .split_once(' ')
            .and_then(|(_, line)| line.split_once('='));
        match entry {
            Some(("path", value)) => path = Some(value.to_owned()),
            Some(("size", value)) => length = value.parse().ok(),
            _ => {}
        }
    }
    (path, length)
}

impl Tar {
    pub fn open(path: &Path) -> io::Result<Self> {
        Ok(Self {
            path: path.to_owned(),
            file: File::open(path)?,
            at: 0,
        })
    }

    fn next(&mut self) -> io::Result<Option<(String, Piece)>> {
        loop {
            self.file.seek(SeekFrom::Start(self.at))?;
            let Some((head, read)) = TarHead::read(&mut self.file)? else {
                return Ok(None);
            };
            let at = self.at + read;
            self.at = at.checked_add(head.space).ok_or_else(damaged)?;
            if head.is_file {
                let piece = Piece {
                    file: self.path.clone(),
                    at: Start::At(at),
                    length: head.length,
                    packing: Packing::Plain,
                };
                return Ok(Some((head.name, piece)));
            }
        }
    }
}

/// A backup of Soulshale: a list of files whose contents lie beside it, each one once for all
/// backups.
pub struct Manifest {
    lines: BufReader<File>,
    objects: PathBuf,
}

impl Debug for Manifest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Manifest").field(&self.objects).finish()
    }
}

impl Manifest {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut manifest = Self {
            lines: BufReader::new(File::open(path)?),
            objects: path.with_file_name("objects"),
        };
        match manifest.line()? {
            Some(first) if first == "soulshale-backup 1" => Ok(manifest),
            // A later version of the format.
            Some(first) if first.starts_with("soulshale-backup ") => {
                Err(ErrorKind::Unsupported.into())
            }
            _ => Err(damaged()),
        }
    }

    fn line(&mut self) -> io::Result<Option<String>> {
        let mut line = String::new();
        let read = self.lines.by_ref().take(MOST_NAME).read_line(&mut line)?;
        if read == 0 {
            return Ok(None);
        }
        // The last line of a file that is cut off has no end.
        let line = line.strip_suffix('\n').ok_or_else(damaged)?;
        Ok(Some(line.trim_end_matches('\r').to_owned()))
    }

    fn next(&mut self) -> io::Result<Option<(String, Piece)>> {
        while let Some(line) = self.line()? {
            let Some(file) = line.strip_prefix("file ") else {
                continue;
            };
            let (about, path) = file.split_once('\t').ok_or_else(damaged)?;
            let mut about = about.split(' ');
            let hash = about.next().unwrap_or_default();
            let length = about.next().and_then(|length| length.parse().ok());
            // It becomes a part of a path.
            if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(damaged());
            }
            let piece = Piece {
                file: self.objects.join(&hash[..2]).join(hash),
                at: Start::At(0),
                length: length.ok_or_else(damaged)?,
                packing: Packing::Plain,
            };
            return Ok(Some((cleaned(&unescaped(path)), piece)));
        }
        Ok(None)
    }
}

/// Objects are packed or not, which only their names tell.
pub fn settled(mut piece: Piece) -> io::Result<Piece> {
    if piece.file.extension().is_none() && !piece.file.exists() {
        piece.file.set_extension("zst");
        return Piece::whole(piece.file, Packing::Zstd);
    }
    Ok(piece)
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        out.push(match char {
            '\\' => match chars.next() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some('r') => '\r',
                Some(other) => other,
                None => break,
            },
            char => char,
        });
    }
    out
}

/// A piece on its way into a file of its own.
pub struct Unpacking {
    source: Box<dyn Read + Send + Sync>,
    into: File,
    path: PathBuf,
}

impl Debug for Unpacking {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Unpacking").field(&self.path).finish()
    }
}

/// Copies the next piece and takes its length off `left`; `false` once nothing is left to read.
fn copy_piece(source: &mut dyn Read, into: &mut File, left: &mut u64) -> io::Result<bool> {
    let mut piece = Vec::with_capacity(PIECE);
    source.take(PIECE as u64).read_to_end(&mut piece)?;
    let length = piece.len() as u64;
    *left = left.checked_sub(length).ok_or(ErrorKind::FileTooLarge)?;
    into.write_all(&piece)?;
    Ok(length > 0)
}

impl Unpacking {
    pub fn begin(piece: &Piece, path: PathBuf) -> io::Result<Self> {
        Ok(Self {
            source: piece.read()?,
            into: File::create(&path)?,
            path,
        })
    }

    /// Goes on for a moment; answers the unpacked piece once it is there. `left` is how much more may
    /// be written.
    pub fn step(&mut self, left: &mut u64) -> io::Result<Option<Piece>> {
        if copy_piece(&mut self.source, &mut self.into, left)? {
            return Ok(None);
        }
        Piece::whole(self.path.clone(), Packing::Plain).map(Some)
    }
}

/// A tar file that is packed as a whole. To find a file in it all before has to be unpacked, so
/// everything that is wanted is written away on the one way through.
pub struct PackedTar {
    source: Box<dyn Read + Send + Sync>,
    folder: PathBuf,
    count: usize,
    /// The file that is written now.
    current: Option<(String, File, PathBuf)>,
    /// What is left of the file in the archive, and what fills its last block.
    unread: [u64; 2],
}

/// What a step through a packed tar file has found.
#[derive(Debug)]
pub enum Passed {
    /// Nothing yet.
    Going,
    /// A file that was wanted.
    File(String, Piece),
    /// The end.
    End,
}

impl Debug for PackedTar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PackedTar").field(&self.folder).finish()
    }
}

impl PackedTar {
    /// Files go into `folder`.
    pub fn open(path: &Path, packing: Packing, folder: PathBuf) -> io::Result<Self> {
        let file = BufReader::with_capacity(PIECE, File::open(path)?);
        Ok(Self {
            source: unpacked(file, packing)?,
            folder,
            count: 0,
            current: None,
            unread: [0; 2],
        })
    }

    pub fn step(
        &mut self,
        mut is_wanted: impl FnMut(&str) -> bool,
        left: &mut u64,
    ) -> io::Result<Passed> {
        if self.unread[0] > 0 {
            let mut source = self.source.by_ref().take(self.unread[0]);
            let before = source.limit();
            if let Some((_, into, _)) = &mut self.current {
                copy_piece(&mut source, into, left)?;
            } else {
                io::copy(&mut source.by_ref().take(PIECE as u64), &mut io::sink())?;
            }
            let after = source.limit();
            if after == before {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            self.unread[0] = after;
            return Ok(Passed::Going);
        }
        let filling = std::mem::take(&mut self.unread[1]);
        io::copy(&mut self.source.by_ref().take(filling), &mut io::sink())?;
        if let Some((name, _, path)) = self.current.take() {
            return Ok(Passed::File(name, Piece::whole(path, Packing::Plain)?));
        }
        let Some((head, _)) = TarHead::read(&mut self.source)? else {
            return Ok(Passed::End);
        };
        self.unread = [head.length, head.space - head.length];
        if head.is_file && is_wanted(&head.name) {
            let path = self.folder.join(self.count.to_string());
            self.count += 1;
            self.current = Some((head.name, File::create(&path)?, path));
        }
        Ok(Passed::Going)
    }
}
