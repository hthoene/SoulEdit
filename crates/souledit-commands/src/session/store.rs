//! Keeps the sessions in memory and as small files. Files are only touched by the functions that
//! say so; they belong into the background.

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::time::{Duration, SystemTime};
use std::{fs, io};

use souledit_core::history::{self, Folder, HistoryError, WeakHistory};

use super::{Sender, Session};

/// The history of a session on disk.
pub type History = history::History<Folder>;

/// The file with what a session remembers, in the folder of the session.
const FILE: &str = "session.json";
/// The folder with its history, next to it.
const HISTORY: &str = "history";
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
    /// The tick of the last click with a brush.
    clicked: AtomicU64,
}

#[derive(Debug)]
struct State {
    session: Session,
    file: FileState,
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
    /// The session is newer, and somebody will save it.
    Planned,
}

impl FileState {
    const fn is_newer(self) -> bool {
        matches!(self, Self::Changed | Self::Planned)
    }
}

impl Slot {
    fn new(sender: Sender, file: FileState) -> Arc<Self> {
        Arc::new(Self {
            sender,
            state: Mutex::new(State {
                session: Session::default(),
                file,
                online: true,
            }),
            file: Mutex::new(()),
            history: OnceLock::new(),
            clicked: AtomicU64::new(0),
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
        change(&mut state.session)
    }

    /// Whether the caller has to see to it that the session is saved soon. Answers `true` once
    /// until it has been saved.
    pub fn plan_saving(&self) -> bool {
        let mut state = self.state();
        let wanted = state.file == FileState::Changed && self.is_stored();
        if wanted {
            state.file = FileState::Planned;
        }
        wanted
    }

    /// Whether a click with a brush at this tick is not a part of the one before: clients report
    /// some twice, at the latest in the next tick, and repeat a held button only every fourth.
    pub fn is_new_click(&self, tick: u64) -> bool {
        let is_new = tick > self.clicked.load(Relaxed) + 1;
        if is_new {
            self.clicked.store(tick, Relaxed);
        }
        is_new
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
        let [block, entity] = OTHERS;
        match self.sender {
            Sender::Player(uuid) => {
                let hex = format!("{uuid:032x}");
                format!(
                    "{}-{}-{}-{}-{}",
                    &hex[..8],
                    &hex[8..12],
                    &hex[12..16],
                    &hex[16..20],
                    &hex[20..]
                )
            }
            Sender::Console => "console".to_owned(),
            Sender::Block(world, [x, y, z]) => format!("{block}{world:x}-{x}-{y}-{z}"),
            Sender::Entity(uuid) => format!("{entity}{uuid:032x}"),
        }
    }
}

impl Sessions {
    /// No sessions yet; each has a folder in `folder`.
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            slots: RwLock::default(),
            histories: Mutex::default(),
        }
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
            let folder = self.folder.join(slot.name()).join(HISTORY);
            let history = History::open(Folder::new(folder))?;
            histories.retain(|_, history| history.upgrade().is_some());
            histories.insert(slot.sender, history.downgrade());
            history
        };
        Ok(slot.history.get_or_init(|| history).clone())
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
            Slot::new(sender, file)
        }))
    }

    /// A player comes, or the console starts: [`load`](Self::load) has to follow.
    pub fn join(&self, sender: Sender) -> Arc<Slot> {
        let slot = self.get(sender);
        slot.state().online = true;
        slot
    }

    /// Reads the file of a session if that has not happened yet. A session unused for `keep` before
    /// `now` is deleted with its history. A damaged file is put aside and the session is new; the error
    /// says so.
    pub fn load(&self, slot: &Slot, now: SystemTime, keep: Duration) -> io::Result<()> {
        let _file = slot.file.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_ready() {
            return Ok(());
        }
        let folder = self.folder.join(slot.name());
        let path = folder.join(FILE);
        let read = delete_old(&folder, now, keep).and_then(|()| read(&path));
        let mut state = slot.state();
        state.file = FileState::Same;
        match read {
            Ok(session) => {
                state.session = session.unwrap_or_default();
                Ok(())
            }
            Err(error) => {
                drop(state);
                if error.kind() == ErrorKind::InvalidData {
                    fs::rename(&path, path.with_extension("json.damaged"))?;
                }
                Err(error)
            }
        }
    }

    /// Writes a session to its file if it has changed.
    pub fn save(&self, slot: &Slot) -> io::Result<()> {
        let _file = slot.file.lock().unwrap_or_else(PoisonError::into_inner);
        let json = {
            let mut state = slot.state();
            if !state.file.is_newer() || !slot.is_stored() {
                return Ok(());
            }
            state.file = FileState::Same;
            serde_json::to_vec(&state.session)
        };
        let folder = self.folder.join(slot.name());
        let path = folder.join(FILE);
        let written = json.map_err(io::Error::from).and_then(|json| {
            fs::create_dir_all(&folder)?;
            // The old file stays whole until the new one is.
            let part = path.with_extension("part");
            fs::write(&part, json)?;
            fs::rename(&part, &path)
        });
        if written.is_err() {
            slot.state().file = FileState::Changed;
        }
        written
    }

    /// Saves the session of a player who has left and forgets it, unless the player is back.
    /// Session and history count as used today.
    pub fn leave(&self, sender: Sender, now: SystemTime) -> io::Result<()> {
        let Some(slot) = self.read().get(&sender).cloned() else {
            return Ok(());
        };
        let folder = self.folder.join(slot.name());
        let path = folder.join(FILE);
        if folder.exists() && !path.exists() {
            // The history needs somebody who says when it was used.
            slot.change(|_| ());
        }
        self.save(&slot)?;
        match fs::File::options().append(true).open(path) {
            Ok(file) => file.set_modified(now)?,
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let mut slots = self.write();
        let state = slot.state();
        let has_clipboard = state.session.clipboard().is_some();
        if !state.online && !state.file.is_newer() && !has_clipboard {
            drop(state);
            slots.remove(&sender);
        }
        Ok(())
    }

    /// Empties the clipboards of players who have left; until then they find them again when they
    /// come back.
    pub fn drop_absent_clipboards(&self) {
        self.write().retain(|_, slot| {
            let mut state = slot.state();
            if state.online {
                return true;
            }
            state.session.set_clipboard(None);
            // Whoever saves it forgets it then.
            state.file.is_newer()
        });
    }

    /// Notes that a player has left; [`leave`](Self::leave) has to follow.
    pub fn quit(&self, sender: Sender) {
        if let Some(slot) = self.read().get(&sender) {
            let mut state = slot.state();
            state.online = false;
            state.session.fast = false;
            state.session.waiting = None;
        }
    }

    /// Saves all sessions; answers with the errors.
    pub fn save_all(&self) -> Vec<io::Error> {
        let slots: Vec<_> = self.read().values().cloned().collect();
        let saved = slots.iter().map(|slot| self.save(slot));
        saved.filter_map(Result::err).collect()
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
        Sessions::new(crate::common::testing::folder(name).join("sessions"))
    }

    fn join(sessions: &Sessions, now: SystemTime) -> Arc<Slot> {
        let slot = sessions.join(ANNA);
        sessions.load(&slot, now, KEEP).unwrap();
        slot
    }

    fn leave(sessions: &Sessions, now: SystemTime) {
        sessions.quit(ANNA);
        sessions.leave(ANNA, now).unwrap();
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
        assert!(!slot.plan_saving());
        slot.change(|session| {
            session.placement = placement;
            session.fast = true;
        });
        assert!(slot.plan_saving());
        assert!(!slot.plan_saving(), "one promise is enough");
        leave(&sessions, now);
        assert_eq!(sessions.count(), 0);

        let slot = join(&sessions, now + DAY);
        assert_eq!(slot.with(|s| (s.placement, s.fast)), (placement, false));
    }

    #[test]
    fn a_player_who_is_back_before_saving_keeps_the_session() {
        let sessions = sessions("back");
        let slot = join(&sessions, SystemTime::now());
        slot.change(|session| session.change_limit = Some(5));
        sessions.quit(ANNA);
        let again = sessions.join(ANNA);
        sessions.leave(ANNA, SystemTime::now()).unwrap();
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
        };
        let tables = tables();
        let tables = history::Tables {
            states: tables.states,
            biomes: tables.biomes,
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
        let later = Sessions::new(sessions.folder().to_owned());
        later.sweep(now, KEEP).unwrap();
        assert!(!sessions.folder().join("block-0-1--2-3").exists());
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
            assert!(!slot.plan_saving());
        }
        assert!(sessions.count() <= MAX_OTHERS);
        assert!(sessions.save_all().is_empty());
        assert!(!sessions.folder().exists());
    }
}
