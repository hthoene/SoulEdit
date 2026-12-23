//! Keeps the sessions in memory and as small files. Files are only touched by the functions that
//! say so; they belong into the background.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::{Duration, SystemTime};
use std::{fs, io};

use super::{Sender, Session};

/// Sessions of command blocks and entities kept at the same time.
const MAX_OTHERS: usize = 256;

/// All sessions.
#[derive(Debug)]
pub struct Sessions {
    folder: PathBuf,
    slots: RwLock<HashMap<Sender, Arc<Slot>>>,
}

/// The place of one session.
#[derive(Debug)]
pub struct Slot {
    sender: Sender,
    state: Mutex<State>,
    /// Held while the file is read or written, so that this happens in order.
    file: Mutex<()>,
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

    const fn is_stored(&self) -> bool {
        matches!(self.sender, Sender::Console | Sender::Player(_))
    }

    fn file_name(&self) -> String {
        match self.sender {
            Sender::Player(uuid) => {
                let hex = format!("{uuid:032x}");
                format!(
                    "{}-{}-{}-{}-{}.json",
                    &hex[..8],
                    &hex[8..12],
                    &hex[12..16],
                    &hex[16..20],
                    &hex[20..]
                )
            }
            _ => "console.json".to_owned(),
        }
    }
}

impl Sessions {
    /// No sessions yet; their files are in `folder`.
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            slots: RwLock::default(),
        }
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

    /// Reads the file of a session if that has not happened yet. Files unused for `keep` before
    /// `now` count as missing. A damaged file is put aside and the session is new; the error
    /// says so.
    pub fn load(&self, slot: &Slot, now: SystemTime, keep: Duration) -> io::Result<()> {
        let _file = slot.file.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_ready() {
            return Ok(());
        }
        let path = self.folder.join(slot.file_name());
        let read = read(&path, now, keep);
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
        let path = self.folder.join(slot.file_name());
        let written = json.map_err(io::Error::from).and_then(|json| {
            fs::create_dir_all(&self.folder)?;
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
    /// The file counts as used today.
    pub fn leave(&self, sender: Sender, now: SystemTime) -> io::Result<()> {
        let Some(slot) = self.read().get(&sender).cloned() else {
            return Ok(());
        };
        self.save(&slot)?;
        match fs::File::options()
            .append(true)
            .open(self.folder.join(slot.file_name()))
        {
            Ok(file) => file.set_modified(now)?,
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let mut slots = self.write();
        let state = slot.state();
        if !state.online && !state.file.is_newer() {
            slots.remove(&sender);
        }
        Ok(())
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

    /// Deletes the files that nobody has used for `keep` before `now`.
    pub fn sweep(&self, now: SystemTime, keep: Duration) -> io::Result<()> {
        let entries = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            let data = entry.metadata()?;
            if data.is_file() && is_old(data.modified()?, now, keep) {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}

fn is_old(used: SystemTime, now: SystemTime, keep: Duration) -> bool {
    now.duration_since(used).is_ok_and(|unused| unused > keep)
}

fn read(path: &Path, now: SystemTime, keep: Duration) -> io::Result<Option<Session>> {
    let used = match fs::metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        data => data?.modified()?,
    };
    if is_old(used, now, keep) {
        return Ok(None);
    }
    let json = fs::read(path)?;
    serde_json::from_slice(&json)
        .map(Some)
        .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
}

#[cfg(test)]
mod tests {
    use super::super::{Anchor, Placement};
    use super::*;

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

    #[test]
    fn a_damaged_file_is_put_aside() {
        let sessions = sessions("damaged");
        fs::create_dir_all(sessions.folder()).unwrap();
        let slot = sessions.join(ANNA);
        let file = sessions.folder().join(slot.file_name());
        assert!(file.ends_with("01234567-89ab-cdef-0123-456789abcdef.json"));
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
