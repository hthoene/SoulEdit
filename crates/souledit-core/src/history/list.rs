//! The edits of a session in order, and which of them are taken back.
//!
//! Besides the files of the edits there is `index`, where every change of the list is appended.
//! It saves looking through all files at the start. What it does not know, because the server
//! stopped before, is found out from the files.

use std::collections::HashSet;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::file::{Contents, Ending, Journal};
use super::ledger::{Ledger, digest};
use super::old::OldContent;
use super::recorder::EditRecorder;
use super::replay::Replay;
use super::{Direction, EditInfo, HistoryError, KeepLimits, Tables};
use crate::common::bytes::Bytes;
use crate::common::pos::ChunkPos;
use crate::common::storage::{Storage, StoredFile};
use crate::engine::RecordError;

pub(super) const INDEX: &str = "index";
/// The next index while it is written.
const NEW_INDEX: &str = "index.new";
/// Takes up room that is given back when the disk is full. An edit that ends for this reason can
/// then still be closed and taken back.
const SPARE: &str = "spare";
const SPARE_BYTES: usize = 16 << 10;
/// What the index starts with; the last two bytes are the version.
const PREFACE: [u8; 8] = *b"SEINDX\x01\x00";
/// The length of an entry of the index.
const LINE: usize = 36;
/// So many lines without use may be in the index before it is written anew.
const SPARE_LINES: usize = 256;

/// The history of a session. Copies share it.
#[derive(Debug)]
pub struct History<S>(Arc<Shared<S>>);

/// A history that lasts only as long as somebody else uses it.
#[derive(Debug)]
pub struct WeakHistory<S>(Weak<Shared<S>>);

impl<S> WeakHistory<S> {
    /// The history, if it is still in use.
    pub fn upgrade(&self) -> Option<History<S>> {
        self.0.upgrade().map(History)
    }
}

#[derive(Debug)]
struct Shared<S> {
    storage: S,
    /// The list of the edits of all sessions, and the digest of the name of this one.
    ledger: Option<(Arc<Ledger<S>>, u64)>,
    /// Never held while a whole file is read.
    list: Mutex<List>,
}

#[derive(Debug, Default)]
struct List {
    /// The oldest first. Those taken back are the last ones, apart from damaged ones.
    entries: Vec<Entry>,
    /// The number of the next file.
    next: u32,
    /// The length of the index as far as it is in order.
    index: u64,
    has_spare: bool,
}

/// An edit in the history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts, stored as bits"
)]
pub struct Entry {
    /// The number of its file.
    pub number: u32,
    /// When it was made, in milliseconds since 1970.
    pub time_ms: u64,
    /// The size of its file.
    pub bytes: u64,
    /// How many blocks it has changed.
    pub changed: u64,
    /// Whether it did all it should.
    pub is_complete: bool,
    /// Whether it is taken back and can be repeated.
    pub is_undone: bool,
    /// Whether its file cannot be used.
    pub is_damaged: bool,
    /// Whether an undo or redo of it ended early or left something out, so that some positions
    /// are not in the state that `is_undone` says.
    pub(super) is_mixed: bool,
}

impl Entry {
    fn write(&self) -> [u8; LINE] {
        let mut line = Vec::with_capacity(LINE);
        let flags = [
            self.is_complete,
            self.is_undone,
            self.is_damaged,
            self.is_mixed,
        ];
        let flags = flags
            .iter()
            .rev()
            .fold(0, |all, &f| all << 1 | u32::from(f));
        line.extend_from_slice(&self.number.to_le_bytes());
        line.extend_from_slice(&flags.to_le_bytes());
        for value in [self.time_ms, self.bytes, self.changed] {
            line.extend_from_slice(&value.to_le_bytes());
        }
        line.extend_from_slice(&crc32fast::hash(&line).to_le_bytes());
        line.try_into().unwrap_or([0; LINE])
    }

    fn read(line: &[u8; LINE]) -> Option<Self> {
        let (content, sum) = line.split_last_chunk()?;
        if crc32fast::hash(content) != u32::from_le_bytes(*sum) {
            return None;
        }
        let mut bytes = Bytes(content);
        let number = bytes.u32()?;
        let flags = bytes.u32()?;
        Some(Self {
            number,
            time_ms: bytes.u64()?,
            bytes: bytes.u64()?,
            changed: bytes.u64()?,
            is_complete: flags & 1 != 0,
            is_undone: flags & 2 != 0,
            is_damaged: flags & 4 != 0,
            is_mixed: flags & 8 != 0,
        })
    }
}

pub(super) fn file_name(number: u32) -> String {
    format!("{number:06}.seh")
}

pub(super) fn file_number(name: &str) -> Option<u32> {
    name.strip_suffix(".seh")?.parse().ok()
}

impl<S> Clone for History<S> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<S: Storage> History<S> {
    /// For whoever has to find it again while it is in use: a folder must not be opened twice.
    pub fn downgrade(&self) -> WeakHistory<S> {
        WeakHistory(Arc::downgrade(&self.0))
    }

    /// Reads which edits there are. Edits during which the server stopped are part of it as far
    /// as they were recorded. Touches files.
    pub fn open(storage: S) -> Result<Self, HistoryError> {
        Self::open_with(storage, None)
    }

    /// The same for the history of the session with this name, whose edits the ledger lists.
    pub fn open_in(ledger: &Arc<Ledger<S>>, session: &str) -> Result<Self, HistoryError> {
        let known = (Arc::clone(ledger), digest(session));
        Self::open_with(ledger.folder(session), Some(known))
    }

    fn open_with(storage: S, ledger: Option<(Arc<Ledger<S>>, u64)>) -> Result<Self, HistoryError> {
        let mut list = List::default();
        let names = storage.names()?;
        let mut numbers: Vec<_> = names.iter().filter_map(|name| file_number(name)).collect();
        numbers.sort_unstable();
        list.next = numbers.last().map_or(1, |last| last.saturating_add(1));
        if names.iter().any(|name| name == SPARE) {
            list.has_spare = storage.open(SPARE)?.size()? >= SPARE_BYTES as u64;
        }
        let mut lines = 0;
        if names.iter().any(|name| name == INDEX) {
            let (entries, count) = read_index(&mut storage.open(INDEX)?)?;
            lines = count;
            list.index = (PREFACE.len() + LINE * count) as u64;
            list.entries = entries;
        }
        list.entries
            .retain(|entry| numbers.binary_search(&entry.number).is_ok());
        let known: Vec<_> = list.entries.iter().map(|entry| entry.number).collect();
        for number in numbers {
            if known.binary_search(&number).is_err()
                && let Some(entry) = recover(&storage, number)?
            {
                list.entries.push(entry);
            }
        }
        list.entries.sort_unstable_by_key(|entry| entry.number);
        // An edit after one that was taken back ends the possibility to repeat that one.
        let last = list
            .entries
            .iter()
            .rposition(|e| !e.is_undone && !e.is_damaged);
        let before: Vec<_> = list.entries[..last.unwrap_or(0)].to_vec();
        for entry in before.iter().filter(|entry| entry.is_undone) {
            storage.remove(&file_name(entry.number))?;
            list.entries.retain(|other| other.number != entry.number);
        }
        if list.entries.is_empty() {
            storage.remove(INDEX)?;
            list.index = 0;
        } else if lines == 0
            || known.len() != list.entries.len()
            || lines > known.len() + SPARE_LINES
        {
            list.write_index(&storage)?;
        }
        let list = Mutex::new(list);
        Ok(Self(Arc::new(Shared {
            storage,
            ledger,
            list,
        })))
    }

    fn list(&self) -> MutexGuard<'_, List> {
        // No function leaves the list half changed.
        self.0.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The edits, the oldest first. Those taken back are among them. May wait for a file.
    pub fn entries(&self) -> Vec<Entry> {
        self.list().entries.clone()
    }

    /// What is known about an edit of the list. Touches files.
    pub fn info(&self, number: u32) -> Result<EditInfo, HistoryError> {
        Contents::read_info(&mut self.0.storage.open(&file_name(number))?)
    }

    /// What an edit of the list has replaced, wherever undo and redo stand. Touches files.
    pub fn old_content(
        &self,
        number: u32,
        tables: &Tables,
    ) -> Result<OldContent<S::File>, HistoryError> {
        let entries = self.entries();
        let known = entries.iter().find(|entry| entry.number == number);
        let file = self.0.storage.open(&file_name(number))?;
        OldContent::read_from(file, known.map_or(0, |entry| entry.bytes), tables)
    }

    /// The edit that the next undo or redo is about.
    pub fn next(&self, direction: Direction) -> Option<Entry> {
        let list = self.list();
        let mut usable = list.entries.iter().filter(|entry| !entry.is_damaged);
        match direction {
            Direction::Undo => usable.rfind(|entry| !entry.is_undone),
            Direction::Redo => usable.find(|entry| entry.is_undone),
        }
        .copied()
    }

    /// Who keeps what the next edit of the session replaces. Touches no files yet.
    pub fn recorder(&self, info: EditInfo, tables: Tables, limits: KeepLimits) -> EditRecorder<S> {
        EditRecorder::new(self.clone(), info, tables, limits)
    }

    /// Prepares an undo or redo of the next edit; `None` if there is none. An edit
    /// whose file is damaged gives an error once and is passed over from then on. Touches files.
    pub fn replay(
        &self,
        direction: Direction,
        tables: &Tables,
    ) -> Result<Option<Replay>, HistoryError> {
        self.replay_without(direction, tables, HashSet::new())
    }

    /// The same without the chunks in `gone`: what the edit has changed there is no longer in the
    /// world. They are neither loaded nor changed. Touches files.
    pub fn replay_without(
        &self,
        direction: Direction,
        tables: &Tables,
        gone: HashSet<ChunkPos>,
    ) -> Result<Option<Replay>, HistoryError> {
        let next = self.next(direction);
        next.map(|entry| self.replay_entry(entry, direction, tables, gone))
            .transpose()
    }

    /// Finds an edit by its id. Reads the beginning of one file after the other, those of the
    /// latest edits first. Touches files.
    pub fn find(&self, id: u128) -> Result<Option<Entry>, HistoryError> {
        let mut failed = None;
        for entry in self.entries().into_iter().rev() {
            match self.info(entry.number) {
                Ok(info) if info.id == id => return Ok(Some(entry)),
                Ok(_) => {}
                // It may be another one that cannot be read.
                Err(error) => failed = failed.or(Some(error)),
            }
        }
        failed.map_or(Ok(None), Err)
    }

    /// As [`replay`](Self::replay) for a chosen edit, wherever it stands; `None` if it is in that
    /// state already or no longer there. Where later edits have changed the same blocks, what they
    /// have left there is replaced as well. The chunks in `gone` are left out, as with
    /// [`replay_without`](Self::replay_without). Touches files.
    pub fn replay_one(
        &self,
        number: u32,
        direction: Direction,
        tables: &Tables,
        gone: HashSet<ChunkPos>,
    ) -> Result<Option<Replay>, HistoryError> {
        let is_undone = direction == Direction::Redo;
        let mut entries = self.entries().into_iter();
        let entry = entries.find(|entry| entry.number == number && entry.is_undone == is_undone);
        entry
            .map(|entry| {
                if entry.is_damaged {
                    return Err(HistoryError::Damaged);
                }
                self.replay_entry(entry, direction, tables, gone)
            })
            .transpose()
    }

    fn replay_entry(
        &self,
        entry: Entry,
        direction: Direction,
        tables: &Tables,
        gone: HashSet<ChunkPos>,
    ) -> Result<Replay, HistoryError> {
        let mut file = match self.0.storage.open(&file_name(entry.number)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                // Somebody has deleted it.
                self.list().entries.retain(|e| e.number != entry.number);
                return Err(HistoryError::Damaged);
            }
            file => file?,
        };
        let contents = match Contents::read(&mut file, entry.bytes, Some(tables)) {
            Err(HistoryError::Damaged) => {
                self.change(entry.number, |entry| entry.is_damaged = true)?;
                return Err(HistoryError::Damaged);
            }
            contents => contents?,
        };
        if file.size()? > contents.size {
            file.truncate(contents.size)?;
        }
        // From the first change on it is mixed, until everything is done. A redo that ends early
        // is an edit that ended early: an undo cleans up.
        self.change(entry.number, |entry| {
            entry.is_mixed = true;
            entry.is_undone = false;
        })?;
        self.0.storage.open(INDEX)?.sync()?;
        let journal = Journal::resume(file, &contents, tables)?;
        Ok(Replay::new(
            self.clone(),
            entry,
            direction,
            journal,
            contents,
            tables.clone(),
            gone,
        ))
    }

    /// Deletes all history, also what could not be used. No edit of the session may be running.
    /// Touches files.
    pub fn clear(&self) -> io::Result<()> {
        let mut list = self.list();
        for name in self.0.storage.names()? {
            if let Some(number) = file_number(&name) {
                self.0.storage.remove(&name)?;
                list.entries.retain(|entry| entry.number != number);
            }
        }
        for name in [INDEX, NEW_INDEX, SPARE] {
            self.0.storage.remove(name)?;
        }
        *list = List {
            next: list.next,
            ..List::default()
        };
        self.0.storage.sync()
    }

    /// For an edit that begins, to tell [`note`](Self::note) later.
    pub(super) fn now(&self) -> u64 {
        let ledger = self.0.ledger.as_ref();
        ledger.map_or(0, |(ledger, _)| ledger.now())
    }

    /// Lets the ledger know that an edit or redo that has begun at `since` is over.
    pub(super) fn note(&self, info: &EditInfo, number: u32, since: u64) {
        if let Some((ledger, session)) = &self.0.ledger {
            ledger.add(info, *session, number, since);
        }
    }

    /// Makes the file of a new edit.
    pub(super) fn create(&self) -> io::Result<(u32, S::File)> {
        let number = {
            let mut list = self.list();
            if !list.has_spare {
                let mut file = self.0.storage.create(SPARE)?;
                if let Err(error) = file.write(0, &[0; SPARE_BYTES]) {
                    self.0.storage.remove(SPARE)?;
                    return Err(error);
                }
                list.has_spare = true;
            }
            let number = list.next;
            list.next = number.checked_add(1).ok_or(io::ErrorKind::QuotaExceeded)?;
            number
        };
        Ok((number, self.0.storage.create(&file_name(number))?))
    }

    /// Gives the spare room back.
    pub(super) fn free_spare(&self) {
        self.list().free_spare(&self.0.storage);
    }

    pub(super) fn sync_folder(&self) -> io::Result<()> {
        self.0.storage.sync()
    }

    /// Deletes the file of an edit that has changed nothing.
    pub(super) fn discard(&self, number: u32) -> io::Result<()> {
        self.0.storage.remove(&file_name(number))
    }

    /// Takes an edit into the list. Edits taken back can no longer be repeated, and the oldest
    /// ones make room.
    pub(super) fn add(
        &self,
        number: u32,
        info: &EditInfo,
        bytes: u64,
        ending: &Ending,
        limits: KeepLimits,
    ) -> Result<(), RecordError> {
        let mut list = self.list();
        let list = &mut *list;
        let entry = Entry {
            number,
            time_ms: info.time_ms,
            bytes,
            changed: ending.changed,
            is_complete: ending.complete,
            is_undone: false,
            is_damaged: false,
            is_mixed: false,
        };
        let earliest = info.time_ms.saturating_sub(limits.age_ms);
        let kept = list.entries.iter().filter(|entry| !entry.is_undone);
        let (mut total, mut count) = kept.fold((bytes, 1), |(total, count), entry| {
            (total + entry.bytes, count + 1)
        });
        list.entries.retain(|old| {
            let is_over = total > limits.bytes || count > limits.edits;
            let goes = old.is_undone || old.time_ms < earliest || is_over;
            if goes {
                if !old.is_undone {
                    total -= old.bytes;
                    count -= 1;
                }
                // A file that stays for now is found again at the next start.
                let _ = self.0.storage.remove(&file_name(old.number));
            }
            !goes
        });
        list.entries.push(entry);
        list.save(&self.0.storage, &entry).map_err(Into::into)
    }

    /// An undo or redo is over.
    pub(super) fn replayed(
        &self,
        number: u32,
        direction: Direction,
        bytes: u64,
        is_mixed: bool,
    ) -> io::Result<()> {
        self.change(number, |entry| {
            entry.is_undone = direction == Direction::Undo;
            entry.is_mixed = is_mixed;
            entry.bytes = bytes;
        })
    }

    pub(super) fn change(&self, number: u32, change: impl FnOnce(&mut Entry)) -> io::Result<()> {
        let mut list = self.list();
        let Some(entry) = list.entries.iter_mut().find(|e| e.number == number) else {
            return Ok(());
        };
        change(entry);
        let entry = *entry;
        list.save(&self.0.storage, &entry)
    }
}

impl List {
    fn free_spare(&mut self, storage: &impl Storage) -> bool {
        let is_freed = self.has_spare && storage.remove(SPARE).is_ok();
        self.has_spare &= !is_freed;
        is_freed
    }

    /// Notes the present state of an entry in the index, on a full disk with the spare room.
    fn save(&mut self, storage: &impl Storage, entry: &Entry) -> io::Result<()> {
        match self.append(storage, entry) {
            Err(error)
                if error.kind() == io::ErrorKind::StorageFull && self.free_spare(storage) =>
            {
                self.append(storage, entry)
            }
            result => result,
        }
    }

    fn append(&mut self, storage: &impl Storage, entry: &Entry) -> io::Result<()> {
        if self.index == 0 {
            return self.write_index(storage);
        }
        storage.open(INDEX)?.write(self.index, &entry.write())?;
        self.index += LINE as u64;
        Ok(())
    }

    /// Writes the index anew. The old one stays until the new one is complete.
    fn write_index(&mut self, storage: &impl Storage) -> io::Result<()> {
        let mut content = PREFACE.to_vec();
        for entry in &self.entries {
            content.extend_from_slice(&entry.write());
        }
        let mut file = storage.create(NEW_INDEX)?;
        file.write(0, &content)?;
        file.sync()?;
        drop(file);
        storage.rename(NEW_INDEX, INDEX)?;
        storage.sync()?;
        self.index = content.len() as u64;
        Ok(())
    }
}

/// Reads the index and answers the last state of each entry, sorted by number, and the number of
/// lines in order. Behind the first line that is not, nothing counts: the server stopped while
/// writing it.
pub(super) fn read_index(file: &mut impl StoredFile) -> io::Result<(Vec<Entry>, usize)> {
    let size = usize::try_from(file.size()?).unwrap_or(usize::MAX);
    let mut content = vec![0; size];
    file.read(0, &mut content)?;
    let Some(lines) = content.strip_prefix(&PREFACE) else {
        return Ok((Vec::new(), 0));
    };
    let entries = lines.as_chunks().0.iter().map_while(Entry::read);
    let mut entries: Vec<_> = entries.collect();
    let count = entries.len();
    // The last one of each number counts; sorting keeps their order.
    entries.reverse();
    entries.sort_by_key(|entry| entry.number);
    entries.dedup_by_key(|entry| entry.number);
    Ok((entries, count))
}

/// Finds out what became of an edit that the index does not know. `None` if there is nothing to
/// take back.
fn recover(storage: &impl Storage, number: u32) -> Result<Option<Entry>, HistoryError> {
    let name = file_name(number);
    let mut file = storage.open(&name)?;
    let contents = match Contents::read(&mut file, 0, None) {
        Ok(contents) => contents,
        // It is not even clear what edit it was: nothing came to the disk before the world
        // changed, so it did not.
        Err(HistoryError::Damaged) => {
            storage.remove(&name)?;
            return Ok(None);
        }
        // Another version of the plugin may still use it.
        Err(HistoryError::OtherFormat) => return Ok(None),
        Err(error) => return Err(error),
    };
    if contents.chunks.is_empty() && contents.entities.is_empty() {
        storage.remove(&name)?;
        return Ok(None);
    }
    if file.size()? > contents.size {
        file.truncate(contents.size)?;
    }
    let ending = contents.ending.unwrap_or(Ending {
        changed: contents.changed,
        ..Ending::default()
    });
    Ok(Some(Entry {
        number,
        time_ms: contents.info.time_ms,
        bytes: contents.size,
        changed: ending.changed,
        is_complete: ending.complete,
        is_undone: false,
        is_damaged: false,
        is_mixed: false,
    }))
}
