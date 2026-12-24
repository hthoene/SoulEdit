//! The list of all edits of all sessions: who has changed something where and when, and in which
//! file it is.
//!
//! `edits.log` gets one line of a fixed length for each edit, once this is over. It only grows,
//! and nobody keeps it in memory: whoever asks reads it from the end. What is lost is found again
//! in the files of the edits.

use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use std::io;
use std::mem::take;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::file::Contents;
use super::list::{Entry, INDEX, file_name, file_number, read_index};
use super::{EditInfo, HistoryError};
use crate::common::bytes::Bytes;
use crate::common::pos::{BlockBox, BlockPos};
use crate::common::storage::{Storage, StoredFile};

const FILE: &str = "edits.log";
/// The next one while it is written.
const NEW_FILE: &str = "edits.log.new";
/// What it starts with; the last byte is the version.
const MARK: [u8; 7] = *b"SELEDG\x01";
/// The mark, and whether all edits are in it.
const PREFACE: usize = MARK.len() + 1;
/// The length of a line.
const LINE: usize = 76;
/// How many lines are read at once.
const LINES_AT_ONCE: usize = 1 << 12;
/// How many files a step of an import opens.
const FILES_AT_ONCE: usize = 32;
/// So many lines without use may be in it before it is written anew.
const SPARE_LINES: u64 = 1 << 10;

/// Where the histories of all sessions lie.
pub trait Histories<S>: Debug + Send + Sync {
    /// The names of all sessions that may have one.
    fn names(&self) -> io::Result<Vec<String>>;

    /// The folder with the history of a session.
    fn folder(&self, name: &str) -> S;
}

/// The list of all edits. Functions that touch files say so.
#[derive(Debug)]
pub struct Ledger<S> {
    storage: S,
    histories: Box<dyn Histories<S>>,
    state: Mutex<State>,
    /// Shared by all who wait for it.
    import: Mutex<Option<Import<S>>>,
    /// How many lines were added in this run of the server.
    added: AtomicU64,
}

#[derive(Debug, Default)]
struct State {
    /// Where the next line goes, once that is known.
    end: Option<u64>,
    /// Whether some edits are not in it.
    is_partial: bool,
    /// Lines added while an import reads the files.
    meanwhile: Option<Vec<u8>>,
}

/// Lines read from the files of the edits.
#[derive(Debug)]
struct Import<S> {
    sessions: Vec<String>,
    files: Vec<u32>,
    now: Option<(u64, S)>,
    lines: Vec<Line>,
    /// The lines that the list had, with their numbers.
    known: Vec<(u64, Line)>,
}

/// What the list knows of an edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Line {
    /// The id of the edit. Another file may have got the number since.
    pub id: u128,
    /// The [`digest`] of the name of the session.
    pub session: u64,
    /// The digest of the id of the world.
    pub world: u64,
    pub number: u32,
    pub time_ms: u64,
    pub bounds: BlockBox,
    /// How many of the lines right before this one were added while the edit ran. It is not known
    /// which of these edits came first where they meet.
    pub beside: u32,
}

/// A number for a text, the same in every run (FNV-1a). Whoever finds something by it compares the
/// text itself, or an id.
pub(super) fn digest(text: &str) -> u64 {
    let step = |hash: u64, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    text.bytes().fold(0xcbf2_9ce4_8422_2325, step)
}

impl Line {
    pub fn new(info: &EditInfo, session: u64, number: u32, beside: u32) -> Self {
        Self {
            id: info.id,
            session,
            world: digest(&info.world),
            number,
            time_ms: info.time_ms,
            bounds: info.bounds,
            beside,
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        let start = out.len();
        out.extend_from_slice(&self.id.to_le_bytes());
        for value in [self.session, self.world, self.time_ms] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for BlockPos { x, y, z } in [self.bounds.min(), self.bounds.max()] {
            for coordinate in [x, y, z] {
                out.extend_from_slice(&coordinate.to_le_bytes());
            }
        }
        for value in [self.number, self.beside] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        let sum = crc32fast::hash(&out[start..]);
        out.extend_from_slice(&sum.to_le_bytes());
    }

    fn read(line: &[u8; LINE]) -> Option<Self> {
        let (content, sum) = line.split_last_chunk()?;
        if crc32fast::hash(content) != u32::from_le_bytes(*sum) {
            return None;
        }
        let mut bytes = Bytes(content);
        let id = bytes.u128()?;
        let [session, world, time_ms] = [bytes.u64()?, bytes.u64()?, bytes.u64()?];
        let mut corner = || Some(BlockPos::new(bytes.i32()?, bytes.i32()?, bytes.i32()?));
        let bounds = BlockBox::new(corner()?, corner()?);
        Some(Self {
            id,
            session,
            world,
            number: bytes.u32()?,
            time_ms,
            bounds,
            beside: bytes.u32()?,
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // What a panic leaves half done is found out from the files.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<S: Storage> Ledger<S> {
    /// The list in `storage` of the edits in `histories`. Touches no files yet.
    pub fn new(storage: S, histories: impl Histories<S> + 'static) -> Arc<Self> {
        Arc::new(Self {
            storage,
            histories: Box::new(histories),
            state: Mutex::default(),
            import: Mutex::default(),
            added: AtomicU64::new(0),
        })
    }

    /// For an edit that begins, to know later what ran beside it.
    pub(super) fn now(&self) -> u64 {
        self.added.load(Relaxed)
    }

    /// Adds an edit that has begun at `since`. If that fails, the next question looks for it in the
    /// files. Touches files.
    pub(super) fn add(&self, info: &EditInfo, session: u64, number: u32, since: u64) {
        let mut state = lock(&self.state);
        let beside = self.added.load(Relaxed).saturating_sub(since);
        let beside = u32::try_from(beside).unwrap_or(u32::MAX);
        let mut line = Vec::with_capacity(LINE);
        Line::new(info, session, number, beside).write(&mut line);
        if let Some(meanwhile) = &mut state.meanwhile {
            meanwhile.extend_from_slice(&line);
        }
        if self.append(&mut state, &line).is_err() {
            state.is_partial = true;
        }
        self.added.fetch_add(1, Relaxed);
    }

    fn append(&self, state: &mut State, lines: &[u8]) -> io::Result<()> {
        let mut file = match self.storage.open(FILE) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                // There may be edits already.
                let mut file = self.storage.create(FILE)?;
                file.write(0, &preface(false))?;
                state.end = Some(PREFACE as u64);
                file
            }
            Err(error) => return Err(error),
        };
        let end = match state.end {
            Some(end) => end,
            None if let Some((end, _)) = self.look(&mut file)? => end,
            None => {
                file.truncate(0)?;
                file.write(0, &preface(false))?;
                PREFACE as u64
            }
        };
        file.write(end, lines)?;
        state.end = Some(end + lines.len() as u64);
        Ok(())
    }

    /// Where the last whole line ends, and whether all edits are there; `None` if it is not ours.
    #[allow(clippy::unused_self, reason = "it is about the file of the ledger")]
    fn look(&self, file: &mut S::File) -> io::Result<Option<(u64, bool)>> {
        let size = file.size()?;
        let mut start = [0; PREFACE];
        if size < PREFACE as u64 {
            return Ok(None);
        }
        file.read(0, &mut start)?;
        let lines = (size - PREFACE as u64) / LINE as u64;
        let end = PREFACE as u64 + lines * LINE as u64;
        Ok(start.strip_prefix(&MARK).map(|whole| (end, whole == [1])))
    }

    /// Whether it has to be [read anew](Self::import) before anybody can ask. Touches files.
    pub(super) fn is_partial(&self) -> io::Result<bool> {
        if lock(&self.state).is_partial {
            return Ok(true);
        }
        let known = match self.storage.open(FILE) {
            Ok(mut file) => self.look(&mut file)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        Ok(!known.is_some_and(|(_, is_whole)| is_whole))
    }

    /// Reads it anew from the files of all edits, in steps of a few milliseconds. Lines that it has stay
    /// as they are; the others are put in as if one edit had run after another. `true` once it is
    /// done. Whoever calls it while another one is at it helps. Touches files.
    pub fn import(&self) -> io::Result<bool> {
        let mut running = lock(&self.import);
        let import = match &mut *running {
            Some(import) => import,
            none => {
                let sessions = self.histories.names()?;
                let mut state = lock(&self.state);
                let known = self.all_lines()?;
                state.meanwhile = Some(Vec::new());
                none.insert(Import {
                    sessions,
                    files: Vec::new(),
                    now: None,
                    lines: Vec::new(),
                    known,
                })
            }
        };
        if import.step(&*self.histories)? {
            return Ok(false);
        }
        let (lines, known) = (take(&mut import.lines), take(&mut import.known));
        *running = None;
        let mut state = lock(&self.state);
        let meanwhile = state.meanwhile.take().unwrap_or_default();
        let newest = meanwhile.as_chunks().0.iter().filter_map(Line::read);
        let mut content = preface(true);
        for line in merged(lines, &known, newest) {
            line.write(&mut content);
        }
        content.extend(meanwhile);
        self.replace(&mut state, &content)?;
        Ok(true)
    }

    /// The lines from the first to the last one, with their numbers.
    fn all_lines(&self) -> io::Result<Vec<(u64, Line)>> {
        let mut reader = match self.backwards() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            reader => reader?,
        };
        let mut all = Vec::new();
        while let Some(lines) = reader.next()? {
            all.extend(lines);
        }
        all.reverse();
        Ok(all)
    }

    fn replace(&self, state: &mut State, content: &[u8]) -> io::Result<()> {
        let mut file = self.storage.create(NEW_FILE)?;
        file.write(0, content)?;
        file.sync()?;
        drop(file);
        self.storage.rename(NEW_FILE, FILE)?;
        state.end = Some(content.len() as u64);
        state.is_partial = false;
        Ok(())
    }

    /// Adds the edits during which the server stopped, and leaves out those whose files are gone if
    /// they are more than half. For the start of the server. Touches files.
    pub fn tidy(&self) -> io::Result<()> {
        let since = self.now();
        if self.is_partial()? {
            return self.begin(since);
        }
        let (mut files, mut unknown) = (HashSet::new(), HashMap::new());
        for name in self.histories.names()? {
            let (session, folder) = (digest(&name), self.histories.folder(&name));
            let names = folder.names()?;
            let numbers: Vec<_> = names.iter().filter_map(|name| file_number(name)).collect();
            if numbers.is_empty() {
                continue;
            }
            let known = known_edits(&folder)?;
            for &number in &numbers {
                let is_known = known.binary_search_by_key(&number, |entry| entry.number);
                if is_known.is_err()
                    && let Some(info) = info_of(&folder, number)?
                {
                    unknown.insert((session, number), info);
                }
            }
            files.extend(numbers.into_iter().map(|number| (session, number)));
        }
        // The index of a player who has not come back does not know them either.
        let mut reader = self.backwards()?;
        while !unknown.is_empty()
            && let Some(lines) = reader.next()?
        {
            for (_, line) in lines {
                let file = (line.session, line.number);
                if unknown.get(&file).is_some_and(|info| info.id == line.id) {
                    unknown.remove(&file);
                }
            }
        }
        let mut unknown: Vec<_> = unknown.into_iter().collect();
        unknown.sort_by_key(|(_, info)| info.time_ms);
        for ((session, number), info) in &unknown {
            self.add(info, *session, *number, self.now());
        }
        let mut state = lock(&self.state);
        let mut reader = Backwards::new(self.storage.open(FILE)?, self)?;
        if reader.lines <= 2 * files.len() as u64 + SPARE_LINES {
            return Ok(());
        }
        // Files that came since the folders were read are not among those known.
        let mut new = self.now() - since;
        let mut kept = Vec::new();
        while let Some(lines) = reader.next()? {
            for (_, line) in lines {
                // The last one of a file counts.
                let is_there = files.remove(&(line.session, line.number));
                if is_there || new > 0 {
                    kept.push(line);
                }
                new = new.saturating_sub(1);
            }
        }
        let mut content = preface(true);
        for line in kept.iter().rev() {
            line.write(&mut content);
        }
        self.replace(&mut state, &content)
    }

    /// Begins with a whole one if there are no edits yet. Otherwise the first question reads them.
    fn begin(&self, since: u64) -> io::Result<()> {
        for name in self.histories.names()? {
            let names = self.histories.folder(&name).names()?;
            if names.iter().any(|name| file_number(name).is_some()) {
                return Ok(());
            }
        }
        let mut state = lock(&self.state);
        if self.now() == since {
            self.replace(&mut state, &preface(true))?;
        }
        Ok(())
    }

    /// All lines so far, the last ones first. Touches files.
    pub(super) fn backwards(&self) -> io::Result<Backwards<S::File>> {
        Backwards::new(self.storage.open(FILE)?, self)
    }

    /// The sessions with a history, by the digests of their names. Touches files.
    pub(super) fn sessions(&self) -> io::Result<HashMap<u64, String>> {
        let names = self.histories.names()?.into_iter();
        Ok(names.map(|name| (digest(&name), name)).collect())
    }

    /// The folder with the history of a session.
    pub(super) fn folder(&self, name: &str) -> S {
        self.histories.folder(name)
    }
}

/// The lines the list had and between them, by the beginning of the edits, those found in the files that
/// are neither among them nor among the `newest`.
fn merged(
    mut found: Vec<Line>,
    known: &[(u64, Line)],
    newest: impl Iterator<Item = Line>,
) -> Vec<Line> {
    let file = |line: &Line| (line.session, line.number, line.id);
    let lines = known.iter().map(|(_, line)| *line).chain(newest);
    let files: HashSet<_> = lines.map(|line| file(&line)).collect();
    found.retain(|line| !files.contains(&file(line)));
    found.sort_by_key(|line| line.time_ms);
    let mut found = found.into_iter().peekable();
    let mut all = Vec::with_capacity(known.len() + found.len());
    // Where the known ones are now.
    let mut places = Vec::with_capacity(known.len());
    for (number, line) in known {
        while let Some(older) = found.next_if(|found| found.time_ms <= line.time_ms) {
            all.push(older);
        }
        // What came between those that ran beside it ran beside it too.
        let first = number.saturating_sub(u64::from(line.beside));
        let first = known[..places.len()].partition_point(|(number, _)| *number < first);
        let first = places.get(first).copied().unwrap_or(all.len());
        let beside = u32::try_from(all.len() - first).unwrap_or(u32::MAX);
        places.push(all.len());
        all.push(Line { beside, ..*line });
    }
    all.extend(found);
    all
}

fn preface(is_whole: bool) -> Vec<u8> {
    let mut start = MARK.to_vec();
    start.push(u8::from(is_whole));
    start
}

/// What the index of a history says, sorted by number; nothing if there is none.
pub(super) fn known_edits(folder: &impl Storage) -> io::Result<Vec<Entry>> {
    match folder.open(INDEX) {
        Ok(mut file) => Ok(read_index(&mut file)?.0),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// What is known about an edit; `None` if its file is gone or cannot be used.
fn info_of(folder: &impl Storage, number: u32) -> io::Result<Option<EditInfo>> {
    let mut file = match folder.open(&file_name(number)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    match Contents::read_info(&mut file) {
        Ok(info) => Ok(Some(info)),
        Err(HistoryError::Io(error)) => Err(error),
        Err(_) => Ok(None),
    }
}

impl<S: Storage> Import<S> {
    /// Reads some more files. Answers whether there are more.
    fn step(&mut self, histories: &dyn Histories<S>) -> io::Result<bool> {
        for _ in 0..FILES_AT_ONCE {
            let Some((session, folder)) = &self.now else {
                let Some(name) = self.sessions.pop() else {
                    return Ok(false);
                };
                let folder = histories.folder(&name);
                let names = folder.names()?;
                self.files = names.iter().filter_map(|name| file_number(name)).collect();
                self.now = Some((digest(&name), folder));
                return Ok(true);
            };
            let Some(number) = self.files.pop() else {
                self.now = None;
                return Ok(true);
            };
            let info = info_of(folder, number)?;
            let line = info.map(|info| Line::new(&info, *session, number, 0));
            self.lines.extend(line);
        }
        Ok(true)
    }
}

/// Reads the lines from the last one to the first, also while others are added.
#[derive(Debug)]
pub(super) struct Backwards<F> {
    /// Files need not be shared; this makes whoever holds it fit for that.
    file: Mutex<F>,
    /// How many are left.
    lines: u64,
    buffer: Vec<u8>,
}

impl<F: StoredFile> Backwards<F> {
    fn new<S: Storage<File = F>>(mut file: F, ledger: &Ledger<S>) -> io::Result<Self> {
        let end = ledger.look(&mut file)?.map_or(0, |(end, _)| end);
        Ok(Self {
            file: Mutex::new(file),
            lines: end.saturating_sub(PREFACE as u64) / LINE as u64,
            buffer: Vec::new(),
        })
    }

    /// Some more lines, each with its number from the front. Damaged ones are left out. `None` if
    /// there are no more.
    pub fn next(&mut self) -> io::Result<Option<impl Iterator<Item = (u64, Line)> + '_>> {
        if self.lines == 0 {
            return Ok(None);
        }
        let count = self.lines.min(LINES_AT_ONCE as u64);
        self.lines -= count;
        self.buffer
            .resize(usize::try_from(count).unwrap_or(LINES_AT_ONCE) * LINE, 0);
        let start = PREFACE as u64 + self.lines * LINE as u64;
        let file = self.file.get_mut().unwrap_or_else(PoisonError::into_inner);
        file.read(start, &mut self.buffer)?;
        let lines = self.buffer.as_chunks().0.iter();
        let numbered = (self.lines..).zip(lines.map(Line::read));
        let mut all: Vec<_> = numbered
            .filter_map(|(at, line)| Some((at, line?)))
            .collect();
        all.reverse();
        Ok(Some(all.into_iter()))
    }
}
