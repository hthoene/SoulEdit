//! Keeps the sessions in memory and as small files. Files are only touched by the functions that
//! say so; they belong into the background.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::time::{Duration, SystemTime};
use std::{fs, io};

use souledit_core::clipboard::{
    ClipFile, Content, HeldClipboard, Missing, Opening, Storing, Vault,
};
use souledit_core::common::shape::Selection;
use souledit_core::engine::Memory;
use souledit_core::history::{self, Folder, HistoryError, Tables, WeakHistory};
use soulkit::files;

use super::{Pickaxe, Sender, Session};
use crate::placeholder::Measured;

/// The history of a session on disk.
pub type History = history::History<Folder>;

/// The list of the edits of all sessions.
pub type Ledger = history::Ledger<Folder>;

/// The file with what a session remembers, in the folder of the session.
const FILE: &str = "session.json";
/// The folder with its history, next to it.
const HISTORY: &str = "history";
/// The folder with the clipboard, next to it.
const CLIPBOARD: &str = "clipboard";
/// What the folders of command blocks and entities begin with.
const OTHERS: [&str; 2] = ["block-", "entity-"];
/// Sessions of command blocks and entities kept at the same time.
const MAX_OTHERS: usize = 256;

/// All sessions.
#[derive(Debug)]
pub struct Sessions {
    folder: PathBuf,
    slots: RwLock<HashMap<Sender, Arc<Slot>>>,
    /// All histories in use. That of a player who has left is among them as long as an edit runs.
    histories: Mutex<HashMap<Sender, WeakHistory<Folder>>>,
    /// The edits of all of them.
    ledger: Arc<Ledger>,
    /// The memory of all clipboards.
    memory: Arc<Memory>,
    /// The names of blocks and biomes. Until they are known, clipboards are neither read nor
    /// written.
    tables: RwLock<Option<Tables>>,
    /// The most bytes of a clipboard on disk.
    max_clipboard: AtomicU64,
    /// Whether changes of selections are noted.
    watched: Arc<AtomicBool>,
}

/// The folder with the folders of all sessions.
#[derive(Debug)]
struct Homes(PathBuf);

impl history::Histories<Folder> for Homes {
    fn names(&self) -> io::Result<Vec<String>> {
        let entries = match fs::read_dir(&self.0) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                names.extend(entry.file_name().into_string().ok());
            }
        }
        Ok(names)
    }

    fn folder(&self, name: &str) -> Folder {
        Folder::new(self.0.join(name).join(HISTORY))
    }
}

/// A session on its way to its files, the clipboard first. [`Sessions::go_on`] does the work.
#[derive(Debug)]
pub struct Saving {
    slot: Arc<Slot>,
    now: SystemTime,
    stage: Stage,
    /// Why the clipboard is not on disk.
    failed: Option<Missing>,
}

#[derive(Debug)]
enum Stage {
    Begin,
    Clipboard(Box<Storing>),
    Session,
}

/// The place of one session.
#[derive(Debug)]
pub struct Slot {
    sender: Sender,
    state: Mutex<State>,
    /// Held while the file is read or written, so that this happens in order.
    file: Mutex<()>,
    /// Opened for the first edit, undo or redo.
    history: OnceLock<History>,
    /// The folder for clipboards.
    vault: Arc<Vault>,
    /// The tick of the last click with a brush or tool.
    clicked: AtomicU64,
    /// The blocks that the last edit has changed.
    changed: AtomicU64,
    /// Whether another plugin is asked what a click does.
    asks_plugin: Arc<AtomicBool>,
    /// How large the selection is, if a placeholder has asked for it.
    measured: Mutex<Option<Measured>>,
    /// Whether changes of the selection are noted, the same for all.
    watched: Arc<AtomicBool>,
}

/// As long as this is there, the plugin has not answered.
#[derive(Debug)]
pub struct AsksPlugin(Arc<AtomicBool>);

impl Drop for AsksPlugin {
    fn drop(&mut self) {
        self.0.store(false, Relaxed);
    }
}

#[derive(Debug)]
struct State {
    session: Session,
    /// How often it was changed.
    version: u64,
    file: FileState,
    /// The file of the clipboard that the file of the session names.
    named: Option<Arc<ClipFile>>,
    /// Whether the player is in the game.
    online: bool,
}

/// How a session relates to its file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum FileState {
    /// The file has not been read. Until then the session cannot be used.
    #[default]
    Unread,
    /// Both are the same.
    Same,
    /// The session is newer.
    Changed,
}

impl Slot {
    fn new(sender: Sender, file: FileState, folder: &Path, watched: Arc<AtomicBool>) -> Arc<Self> {
        let folder = folder.join(name_of(sender)).join(CLIPBOARD);
        Arc::new(Self {
            sender,
            vault: Vault::new(Folder::new(folder)),
            state: Mutex::new(State {
                session: Session::default(),
                version: 0,
                file,
                named: None,
                online: true,
            }),
            file: Mutex::new(()),
            history: OnceLock::new(),
            clicked: AtomicU64::new(0),
            changed: AtomicU64::new(0),
            asks_plugin: Arc::default(),
            measured: Mutex::default(),
            watched,
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // Every change is a plain assignment, so a panic elsewhere leaves nothing half done.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whose session it is.
    pub const fn sender(&self) -> Sender {
        self.sender
    }

    /// Whether the session can be used: its file has been read.
    pub fn is_ready(&self) -> bool {
        self.state().file != FileState::Unread
    }

    /// Notes that another plugin is asked what a click does; `None` if one is already.
    pub fn ask_plugin(&self) -> Option<AsksPlugin> {
        let was = self.asks_plugin.swap(true, Relaxed);
        (!was).then(|| AsksPlugin(Arc::clone(&self.asks_plugin)))
    }

    /// Copies something out. Must not call into the server.
    pub fn with<T>(&self, read: impl FnOnce(&Session) -> T) -> T {
        read(&self.state().session)
    }

    /// Changes something. Must not call into the server.
    pub fn change<T>(&self, change: impl FnOnce(&mut Session) -> T) -> T {
        let mut state = self.state();
        if state.file == FileState::Same {
            state.file = FileState::Changed;
        }
        state.version += 1;
        if self.watched.load(Relaxed) && matches!(self.sender, Sender::Player(_)) {
            state.session.selections.watch();
        }
        change(&mut state.session)
    }

    /// What has changed in the selections of a player since this was asked last, by world; nothing as
    /// long as nobody [watches](Sessions::watch_selections).
    pub fn selection_changes(&self) -> Vec<(String, Option<Selection>)> {
        if !self.watched.load(Relaxed) {
            return Vec::new();
        }
        self.state().session.selections.changes()
    }

    /// Another number after each change.
    pub fn version(&self) -> u64 {
        self.state().version
    }

    /// Whether the session has to be saved.
    pub fn is_unsaved(&self) -> bool {
        self.is_stored() && self.state().file == FileState::Changed
    }

    /// Whether a click with a brush or tool at this tick is not a part of the one before: clients report
    /// some twice, at the latest in the next tick, and repeat a held button only every fourth.
    pub fn is_new_click(&self, tick: u64) -> bool {
        let is_new = tick > self.clicked.load(Relaxed) + 1;
        if is_new {
            self.clicked.store(tick, Relaxed);
        }
        is_new
    }

    /// An edit has changed so many blocks. Those that change nothing, such as copying, do not count.
    pub fn has_changed(&self, blocks: u64) {
        if blocks > 0 {
            self.changed.store(blocks, Relaxed);
        }
    }

    /// The blocks changed by the last edit that has changed any.
    pub fn last_changed(&self) -> u64 {
        self.changed.load(Relaxed)
    }

    pub(crate) fn measured(&self) -> MutexGuard<'_, Option<Measured>> {
        self.measured.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The history if it is open; [`Sessions::history`] opens it.
    pub fn history(&self) -> Option<&History> {
        self.history.get()
    }

    const fn is_stored(&self) -> bool {
        matches!(self.sender, Sender::Console | Sender::Player(_))
    }

    /// The name of its folder.
    fn name(&self) -> String {
        name_of(self.sender)
    }

    /// The folder for clipboards.
    pub const fn vault(&self) -> &Arc<Vault> {
        &self.vault
    }
}

/// The name of the folder of a session, by which the list of all edits knows it.
pub fn name_of(sender: Sender) -> String {
    let [block, entity] = OTHERS;
    match sender {
        Sender::Player(id) => uuid(id),
        Sender::Console => "console".to_owned(),
        Sender::Block(world, [x, y, z]) => format!("{block}{world:x}-{x}-{y}-{z}"),
        Sender::Entity(uuid) => format!("{entity}{uuid:032x}"),
    }
}

/// A UUID with its hyphens.
pub fn uuid(id: u128) -> String {
    let hex = format!("{id:032x}");
    let parts = [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ];
    parts.join("-")
}

/// The number of a UUID, with or without hyphens.
pub fn read_uuid(text: &str) -> Option<u128> {
    let hex = text.replace('-', "");
    let is_uuid = hex.len() == 32 && hex.bytes().all(|byte| byte.is_ascii_hexdigit());
    u128::from_str_radix(&hex, 16).ok().filter(|_| is_uuid)
}

impl Sessions {
    /// No sessions yet; each has a folder in `folder`. All clipboards share the memory.
    pub fn new(folder: PathBuf, memory: Arc<Memory>) -> Self {
        let homes = Homes(folder.clone());
        Self {
            ledger: Ledger::new(Folder::new(&folder), homes),
            folder,
            slots: RwLock::default(),
            histories: Mutex::default(),
            memory,
            tables: RwLock::default(),
            max_clipboard: AtomicU64::new(u64::MAX),
            watched: Arc::default(),
        }
    }

    /// Whether somebody wants to know what changes in the selections of players. Without that nothing
    /// is noted.
    pub fn watch_selections(&self, is_wanted: bool) {
        self.watched.store(is_wanted, Relaxed);
    }

    /// The names of blocks and biomes are known, or their tags are new. Clipboards can be read and
    /// written from now on.
    pub fn know(&self, tables: Tables) {
        *self.tables.write().unwrap_or_else(PoisonError::into_inner) = Some(tables);
    }

    /// The names of blocks and biomes, once they are known.
    pub fn tables(&self) -> Option<Tables> {
        let tables = self.tables.read().unwrap_or_else(PoisonError::into_inner);
        tables.clone()
    }

    /// Bounds the bytes of a clipboard on disk.
    pub fn limit_clipboards(&self, bytes: u64) {
        self.max_clipboard.store(bytes, Relaxed);
    }

    /// The most bytes of a clipboard on disk.
    pub fn max_clipboard(&self) -> u64 {
        self.max_clipboard.load(Relaxed)
    }

    /// The history of a session. Touches files if [`Slot::history`] does not know it yet.
    pub fn history(&self, slot: &Slot) -> Result<History, HistoryError> {
        if let Some(history) = slot.history() {
            return Ok(history.clone());
        }
        let mut histories = self
            .histories
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let known = histories.get(&slot.sender).and_then(WeakHistory::upgrade);
        let history = if let Some(history) = known {
            history
        } else {
            let history = History::open_in(&self.ledger, &slot.name())?;
            histories.retain(|_, history| history.upgrade().is_some());
            histories.insert(slot.sender, history.downgrade());
            history
        };
        Ok(slot.history.get_or_init(|| history).clone())
    }

    /// The list of the edits of all sessions.
    pub const fn ledger(&self) -> &Arc<Ledger> {
        &self.ledger
    }

    /// The folder of the files.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// How many sessions are in memory.
    pub fn count(&self) -> usize {
        self.read().len()
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, HashMap<Sender, Arc<Slot>>> {
        self.slots.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, HashMap<Sender, Arc<Slot>>> {
        self.slots.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// The session of a sender. That of a player and of the console has to be
    /// [loaded](Self::load) before it can be used, those of others are new.
    pub fn get(&self, sender: Sender) -> Arc<Slot> {
        if let Some(slot) = self.read().get(&sender) {
            return Arc::clone(slot);
        }
        let mut slots = self.write();
        let other = |sender: &Sender| matches!(sender, Sender::Block(..) | Sender::Entity(_));
        if other(&sender) && slots.keys().filter(|&key| other(key)).count() >= MAX_OTHERS {
            // Nobody misses them for long: command blocks set what they need themselves.
            slots.retain(|key, _| !other(key));
        }
        Arc::clone(slots.entry(sender).or_insert_with(|| {
            let file = if other(&sender) {
                FileState::Same
            } else {
                FileState::Unread
            };
            Slot::new(sender, file, &self.folder, Arc::clone(&self.watched))
        }))
    }

    /// The session of a sender if it is in memory and can be used, for questions about anybody.
    pub fn ready(&self, sender: Sender) -> Option<Arc<Slot>> {
        let slot = self.read().get(&sender).cloned();
        slot.filter(|slot| slot.is_ready())
    }

    /// The session of a player who is in the game, if it can be used.
    pub fn present(&self, player: u128) -> Option<Arc<Slot>> {
        let slot = self.ready(Sender::Player(player))?;
        let is_online = slot.state().online;
        is_online.then_some(slot)
    }

    /// A player comes, or the console starts: [`load`](Self::load) has to follow.
    pub fn join(&self, sender: Sender) -> Arc<Slot> {
        let slot = self.get(sender);
        slot.state().online = true;
        slot
    }

    /// Reads the file of a session if that has not happened yet, and where the parts of its clipboard
    /// lie. A session unused for `keep` before `now` is deleted with its history. A damaged file is put
    /// aside and the session is new; the error says so. A clipboard that cannot be used is gone.
    pub fn load(&self, slot: &Slot, now: SystemTime, keep: Duration) -> io::Result<()> {
        let _file = slot.file.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_ready() {
            return Ok(());
        }
        let folder = self.folder.join(slot.name());
        let path = folder.join(FILE);
        let read = delete_old(&folder, now, keep).and_then(|()| read(&path));
        let mut opened = Ok(());
        let read = read.map(|session| {
            let mut session = session.unwrap_or_default();
            opened = self.open_clipboard(&mut session, &slot.vault);
            session
        });
        let mut state = slot.state();
        state.file = FileState::Same;
        match read {
            Ok(session) => {
                let held = session.clipboard();
                let content = held.and_then(|held| held.clipboard.content().ok());
                state.named = content.and_then(|content| content.file().cloned());
                state.session = session;
                opened
            }
            Err(error) => {
                drop(state);
                if error.kind() == ErrorKind::InvalidData {
                    files::put_aside(&path)?;
                }
                Err(error)
            }
        }
    }

    /// Reads where the parts of the clipboard lie that the file of a session names, and deletes all
    /// others.
    fn open_clipboard(&self, session: &mut Session, vault: &Arc<Vault>) -> io::Result<()> {
        let Some(tables) = self.tables() else {
            return Ok(());
        };
        let (stored, more) = (session.stored.take(), session.stored_more.take());
        let mut opened = Ok(());
        if let Some(stored) = &stored {
            let (vault, memory) = (Arc::clone(vault), Arc::clone(&self.memory));
            let mut opening = Opening::new(vault, stored.file.clone(), tables.clone(), memory);
            let clipboard = loop {
                match opening.step() {
                    Ok(None) => {}
                    Ok(Some(clipboard)) => break Some(clipboard),
                    Err(error) => {
                        opened = Err(error);
                        break None;
                    }
                }
            };
            if let Some(clipboard) = clipboard {
                session.take_stored(clipboard, stored, more);
            }
        }
        let name = stored.filter(|_| session.clipboard().is_some());
        let cleared = vault.clear_but(name.as_ref().map(|stored| &*stored.file));
        opened.and(cleared)
    }

    /// Writes a session to its file if it has changed. It names the clipboard only if this is on disk
    /// as a whole.
    pub fn save(&self, slot: &Slot) -> io::Result<()> {
        let _file = slot.file.lock().unwrap_or_else(PoisonError::into_inner);
        let (json, file) = {
            let mut state = slot.state();
            if state.file != FileState::Changed || !slot.is_stored() {
                drop(state);
                slot.vault.tidy();
                return Ok(());
            }
            state.file = FileState::Same;
            let file = state.session.note_clipboard();
            (serde_json::to_vec(&state.session), file)
        };
        let path = self.folder.join(slot.name()).join(FILE);
        let written = json.map_err(io::Error::from);
        let written = written.and_then(|json| files::write(&path, &json));
        let mut state = slot.state();
        if written.is_err() {
            state.file = FileState::Changed;
            return written;
        }
        if let Some(file) = &file {
            file.keep(true);
        }
        let before = std::mem::replace(&mut state.named, file);
        let is_same =
            |before: &Arc<ClipFile>| state.named.as_ref().is_some_and(|n| Arc::ptr_eq(n, before));
        if let Some(before) = before.filter(|before| !is_same(before)) {
            before.keep(false);
        }
        drop(state);
        slot.vault.tidy();
        Ok(())
    }

    /// Begins to save a session. That of a player who has left is forgotten afterwards; session and
    /// history count as used `now`.
    pub fn saving(slot: &Arc<Slot>, now: SystemTime) -> Saving {
        Saving {
            slot: Arc::clone(slot),
            now,
            stage: Stage::Begin,
            failed: None,
        }
    }

    /// Goes on for a millisecond or two; `true` once all is saved. After that, and after an error,
    /// there is nothing more to do. If only the clipboard could not be written, the rest is saved
    /// before the error comes.
    pub fn go_on(&self, saving: &mut Saving) -> io::Result<bool> {
        let slot = &saving.slot;
        match &mut saving.stage {
            Stage::Begin => {
                saving.stage = Stage::Session;
                match self.storing(slot) {
                    Ok(None) => {}
                    Ok(Some(storing)) => saving.stage = Stage::Clipboard(Box::new(storing)),
                    Err(missing) => saving.failed = Some(missing),
                }
                Ok(false)
            }
            Stage::Clipboard(storing) => {
                match storing.step() {
                    Ok(false) => return Ok(false),
                    // The file of the session has to name it.
                    Ok(true) => slot.change(|_| ()),
                    Err(missing) => saving.failed = Some(missing),
                }
                saving.stage = Stage::Session;
                Ok(false)
            }
            Stage::Session => {
                let is_online = slot.state().online || !slot.is_stored();
                if is_online {
                    self.save(slot)?;
                } else {
                    self.forget(slot, saving.now)?;
                }
                let Some(missing) = saving.failed else {
                    return Ok(true);
                };
                Err(match missing {
                    Missing::Disk(kind) => kind.into(),
                    Missing::FileFull => io::Error::other(
                        "a clipboard is larger than clipboard.max-file-mb in config.toml",
                    ),
                    missing => io::Error::other(format!("a clipboard cannot be kept: {missing:?}")),
                })
            }
        }
    }

    /// Begins to write the clipboard of a session to disk, if it has one that is not there.
    fn storing(&self, slot: &Slot) -> Result<Option<Storing>, Missing> {
        let Some(tables) = self.tables().filter(|_| slot.is_stored()) else {
            return Ok(None);
        };
        let held = slot.with(|session| session.clipboard().cloned());
        let Some(held) = held.filter(|held| held.clipboard.content().is_ok()) else {
            return Ok(None);
        };
        let place = (&slot.vault, self.max_clipboard());
        Storing::new(held.clipboard, place, tables)
    }

    /// Saves the session of a player who has left and forgets it, unless the player is back or the
    /// clipboard is not on disk.
    fn forget(&self, slot: &Slot, now: SystemTime) -> io::Result<()> {
        let folder = self.folder.join(slot.name());
        let path = folder.join(FILE);
        if folder.exists() && !path.exists() {
            // The history needs somebody who says when it was used.
            slot.change(|_| ());
        }
        self.save(slot)?;
        match fs::File::options().append(true).open(path) {
            Ok(file) => file.set_modified(now)?,
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let mut slots = self.write();
        let state = slot.state();
        let is_lost = |held: &HeldClipboard| {
            let content = held.clipboard.content();
            content.map_or_else(
                |missing| missing == Missing::Pending,
                Content::waits_for_disk,
            )
        };
        let is_lost = state.session.clipboard().is_some_and(is_lost);
        if !state.online && state.file != FileState::Changed && !is_lost {
            drop(state);
            slots.remove(&slot.sender);
        }
        Ok(())
    }

    /// Takes the items that are owed to a player, to be handed over now. They are out of the file
    /// before, so nobody gets them twice. Touches files.
    pub fn take_owed(&self, slot: &Slot) -> io::Result<BTreeMap<String, u64>> {
        if slot.with(|session| session.owed.is_empty()) {
            return Ok(BTreeMap::new());
        }
        let owed = slot.change(|session| std::mem::take(&mut session.owed));
        if let Err(error) = self.save(slot) {
            slot.change(|session| session.owe(owed));
            return Err(error);
        }
        Ok(owed)
    }

    /// Notes that a player has left; [`saving`](Self::saving) has to follow.
    pub fn quit(&self, sender: Sender) {
        if let Some(slot) = self.read().get(&sender) {
            let mut state = slot.state();
            state.online = false;
            state.session.fast = false;
            state.session.waiting = None;
            state.session.pickaxe = Pickaxe::default();
        }
    }

    /// The sessions that have to be saved, and those of players who have left. Files of clipboards
    /// that nobody uses any more count too.
    pub fn unsaved(&self) -> Vec<Arc<Slot>> {
        let slots = self.read();
        let is_unsaved = |slot: &&Arc<Slot>| {
            let is_absent = slot.is_stored() && !slot.state().online;
            slot.is_unsaved() || is_absent || slot.vault.is_untidy()
        };
        slots.values().filter(is_unsaved).cloned().collect()
    }

    /// Deletes what nobody has used for `keep` before `now`, and what command blocks and entities
    /// have left in earlier runs of the server: they are other ones now.
    pub fn sweep(&self, now: SystemTime, keep: Duration) -> io::Result<()> {
        let entries = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            entries => entries?,
        };
        let in_use: HashSet<_> = self.read().values().map(|slot| slot.name()).collect();
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if in_use.contains(&name) || !entry.file_type()?.is_dir() {
                continue;
            }
            if OTHERS.iter().any(|others| name.starts_with(others)) {
                fs::remove_dir_all(entry.path())?;
            } else {
                delete_old(&entry.path(), now, keep)?;
            }
        }
        Ok(())
    }
}

/// Deletes the folder of a session that nobody has used for `keep` before `now`.
fn delete_old(folder: &Path, now: SystemTime, keep: Duration) -> io::Result<()> {
    let used = |path: PathBuf| match fs::metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        data => data?.modified().map(Some),
    };
    // Every edit, undo and redo writes into the folder of the history.
    let history = folder.join(HISTORY);
    let used = [folder.join(FILE), history.join("index"), history]
        .into_iter()
        .map(used)
        .collect::<io::Result<Vec<_>>>()?;
    let last = used.into_iter().flatten().max();
    if last.is_some_and(|last| now.duration_since(last).is_ok_and(|unused| unused > keep)) {
        fs::remove_dir_all(folder)?;
    }
    Ok(())
}

fn read(path: &Path) -> io::Result<Option<Session>> {
    let json = match fs::read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        json => json?,
    };
    serde_json::from_slice(&json)
        .map(Some)
        .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
}

#[cfg(test)]
mod tests {
    use souledit_core::common::nbt::EncodedCompound;
    use souledit_core::common::pos::{BlockBox, BlockPos};
    use souledit_core::engine::{End, EntityChange, Recorder as _, Summary};
    use souledit_core::history::{EditInfo, KeepLimits};
    use souledit_core::world::Entity;

    use super::super::{Anchor, Placement};
    use super::*;
    use crate::testing::tables;

    const ANNA: Sender = Sender::Player(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
    const DAY: Duration = Duration::from_hours(24);
    const KEEP: Duration = Duration::from_hours(14 * 24);

    fn sessions(name: &str) -> Sessions {
        Sessions::new(
            soulkit::testing::folder(name).join("sessions"),
            Arc::new(Memory::new(1 << 24)),
        )
    }

    fn join(sessions: &Sessions, now: SystemTime) -> Arc<Slot> {
        let slot = sessions.join(ANNA);
        sessions.load(&slot, now, KEEP).unwrap();
        slot
    }

    fn save_all(sessions: &Sessions, now: SystemTime) {
        for slot in sessions.unsaved() {
            let mut saving = Sessions::saving(&slot, now);
            while !sessions.go_on(&mut saving).unwrap() {}
        }
    }

    fn leave(sessions: &Sessions, now: SystemTime) {
        sessions.quit(ANNA);
        save_all(sessions, now);
    }

    #[test]
    fn a_session_outlives_leaving_but_fast_does_not() {
        let sessions = sessions("outlives");
        let now = SystemTime::now();
        let placement = Placement {
            anchor: Anchor::Here([1, -2, 3]),
            offset: [0, 5, 0],
        };
        let slot = join(&sessions, now);
        assert!(!slot.is_unsaved());
        slot.change(|session| {
            session.placement = placement;
            session.fast = true;
            session.pickaxe.is_on = true;
        });
        assert!(slot.is_unsaved());
        leave(&sessions, now);
        assert_eq!(sessions.count(), 0);

        let slot = join(&sessions, now + DAY);
        assert_eq!(slot.with(|s| (s.placement, s.fast)), (placement, false));
        assert!(!slot.with(|s| s.pickaxe.is_on));
    }

    #[test]
    fn a_player_who_is_back_before_saving_keeps_the_session() {
        let sessions = sessions("back");
        let slot = join(&sessions, SystemTime::now());
        slot.change(|session| session.change_limit = Some(5));
        sessions.quit(ANNA);
        let again = sessions.join(ANNA);
        save_all(&sessions, SystemTime::now());
        assert_eq!(sessions.count(), 1);
        assert_eq!(again.with(|session| session.change_limit), Some(5));
    }

    #[test]
    fn sessions_are_not_usable_before_their_file_is_read() {
        let sessions = sessions("ready");
        let slot = sessions.get(ANNA);
        assert!(!slot.is_ready());
        sessions.load(&slot, SystemTime::now(), KEEP).unwrap();
        assert!(slot.is_ready());
        assert!(sessions.get(Sender::Entity(1)).is_ready());
    }

    #[test]
    fn unused_sessions_are_forgotten() {
        let sessions = sessions("unused");
        let now = SystemTime::now();
        join(&sessions, now).change(|session| session.change_limit = Some(5));
        leave(&sessions, now);
        sessions.sweep(now + KEEP, KEEP).unwrap();
        let used = join(&sessions, now + KEEP);
        assert_eq!(used.with(|session| session.change_limit), Some(5));
        leave(&sessions, now + KEEP);

        let late = now + KEEP + KEEP + DAY;
        let slot = join(&sessions, late);
        assert_eq!(slot.with(|session| session.change_limit), None);
        sessions.sweep(late, KEEP).unwrap();
        assert_eq!(fs::read_dir(sessions.folder()).unwrap().count(), 0);
    }

    /// Notes an edit of entities.
    fn edit(sessions: &Sessions, slot: &Slot) {
        let info = EditInfo {
            id: 1,
            player: 1,
            time_ms: 0,
            seed: 0,
            bounds: BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(0, 0, 0)),
            world: "minecraft:overworld".to_owned(),
            command: "//edit".to_owned(),
        };
        let keep = KeepLimits {
            age_ms: u64::MAX,
            bytes: u64::MAX,
            edits: u64::MAX,
        };
        let tables = tables();
        let tables = history::Tables {
            states: tables.states,
            biomes: tables.biomes,
            upgrade: None,
        };
        let history = sessions.history(slot).unwrap();
        let mut recorder = history.recorder(info, tables, keep);
        let entity = Entity {
            uuid: 1,
            pos: [0.0; 3],
            data: EncodedCompound::empty(),
        };
        recorder
            .record_entities(EntityChange::Added, &[entity])
            .unwrap();
        recorder.finish(&DONE, &[]).unwrap();
    }

    const DONE: Summary = Summary {
        end: End::Done,
        changed: 0,
        entities: 1,
        left_out: 0,
        not_loaded: 0,
        updated: 0,
        unpaid: Vec::new(),
        took_ns: 1,
    };

    #[test]
    fn a_history_is_never_open_twice() {
        let sessions = sessions("history-once");
        let slot = join(&sessions, SystemTime::now());
        assert!(slot.history().is_none());
        // As an edit does that still runs.
        let used = sessions.history(&slot).unwrap();
        leave(&sessions, SystemTime::now());
        drop(slot);
        let slot = join(&sessions, SystemTime::now());
        assert!(slot.history().is_none());
        edit(&sessions, &slot);
        assert_eq!(used.entries().len(), 1);
    }

    #[test]
    fn history_lasts_as_long_as_its_session() {
        let sessions = sessions("history-lasts");
        let now = SystemTime::now();
        let count = |slot: &Slot| sessions.history(slot).unwrap().entries().len();
        edit(&sessions, &join(&sessions, now));
        leave(&sessions, now + KEEP);
        sessions.sweep(now + KEEP + KEEP, KEEP).unwrap();
        let slot = join(&sessions, now + KEEP + KEEP);
        assert_eq!(count(&slot), 1);
        leave(&sessions, now + KEEP + KEEP);
        drop(slot);
        assert_eq!(count(&join(&sessions, now + KEEP * 3 + DAY)), 0);

        let block = sessions.get(Sender::Block(0, [1, -2, 3]));
        edit(&sessions, &block);
        sessions.sweep(now, KEEP).unwrap();
        assert_eq!(count(&block), 1);
        let later = Sessions::new(sessions.folder().to_owned(), Arc::new(Memory::new(0)));
        later.sweep(now, KEEP).unwrap();
        assert!(!sessions.folder().join("block-0-1--2-3").exists());
    }

    #[test]
    fn owed_items_are_out_of_the_file_before_they_are_handed_over() {
        let sessions = sessions("owed");
        let now = SystemTime::now();
        let slot = join(&sessions, now);
        let owed = BTreeMap::from([("minecraft:stone".to_owned(), 70)]);
        for _ in 0..2 {
            slot.change(|session| session.owe(owed.clone()));
        }
        leave(&sessions, now);
        drop(slot);
        let slot = join(&sessions, now);
        assert_eq!(sessions.take_owed(&slot).unwrap()["minecraft:stone"], 140);
        // The server stops before anything else is saved.
        let later = Sessions::new(sessions.folder().to_owned(), Arc::new(Memory::new(0)));
        let slot = join(&later, now);
        assert!(later.take_owed(&slot).unwrap().is_empty());
    }

    #[test]
    fn a_damaged_file_is_put_aside() {
        let sessions = sessions("damaged");
        let slot = sessions.join(ANNA);
        let folder = sessions
            .folder()
            .join("01234567-89ab-cdef-0123-456789abcdef");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("session.json");
        fs::write(&file, "{\"placement\":").unwrap();
        assert!(sessions.load(&slot, SystemTime::now(), KEEP).is_err());
        assert!(slot.is_ready());
        slot.change(|session| session.change_limit = Some(5));
        sessions.save(&slot).unwrap();
        assert!(file.with_extension("json.damaged").exists());
        assert!(file.exists());
    }

    #[test]
    fn sessions_of_command_blocks_are_bounded_and_never_saved() {
        let sessions = sessions("bounded");
        for x in 0..1_000 {
            let slot = sessions.get(Sender::Block(0, [x, 0, 0]));
            slot.change(|session| session.change_limit = Some(5));
            assert!(!slot.is_unsaved());
        }
        assert!(sessions.count() <= MAX_OTHERS);
        save_all(&sessions, SystemTime::now());
        assert!(!sessions.folder().exists());
    }
}
