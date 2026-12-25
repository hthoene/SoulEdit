//! Which worlds have had a name. Edits and deleted chunks are noted under the id of their world, and
//! a new world can have the id of an old one. So each gets a key: the first world of an id the id
//! itself, as all files from before have it, and every other one `<id>#<uuid>`. What is noted under
//! the key of a world that is not loaded counts as that of a deleted world, and is there again when
//! the world is.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use soulkit::files::{self, Problem};
use soulkit::message::{Message, Tone};
use soulkit::uuid;

/// The name of the file.
pub const FILE: &str = "worlds.json";

/// How many worlds of an id are remembered; an arena may be made anew every hour.
const MOST: usize = 100;

/// See the module.
#[derive(Debug)]
pub struct Identities {
    file: PathBuf,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    worlds: Worlds,
    /// Whether the file says something else.
    is_new: bool,
}

/// By the id of the dimension.
type Worlds = BTreeMap<String, Vec<Known>>;

/// A world that has had an id. The one that has it now is the last of them, and before it stands
/// the one that had it before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Known {
    uuid: String,
    key: String,
}

impl Identities {
    /// Those in the file. A damaged one is put aside: then each world that is there counts as the
    /// first one of its name. Touches files.
    pub fn open(file: PathBuf) -> (Self, Option<Problem>) {
        let read = match std::fs::read(&file) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Worlds::default()),
            read => read.and_then(|content| Ok(serde_json::from_slice(&content)?)),
        };
        let (worlds, problem) = match read {
            Ok(worlds) => (worlds, None),
            Err(error) => {
                let aside = files::put_aside(&file);
                let aside = aside
                    .ok()
                    .and_then(|path| Some(path.file_name()?.to_owned()));
                let aside = aside.unwrap_or_default().to_string_lossy().into_owned();
                let what = Message::new("history.worlds-damaged");
                let what = what.arg(error.to_string()).arg(aside);
                (Worlds::default(), Some(Problem::of(FILE, what)))
            }
        };
        let state = State {
            worlds,
            is_new: false,
        };
        let state = Mutex::new(state);
        (Self { file, state }, problem)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The world with this id is loaded and has this identity. Answers whether another one had the
    /// id before.
    pub fn loaded(&self, id: &str, identity: u128) -> bool {
        let mut state = self.state();
        let uuid = uuid::write(identity);
        let known = state.worlds.entry(id.to_owned()).or_default();
        if known.last().is_some_and(|last| last.uuid == uuid) {
            return false;
        }
        let is_other = !known.is_empty();
        let own = known.iter().position(|one| one.uuid == uuid);
        let own = match own {
            Some(at) => known.remove(at),
            None if is_other => Known {
                key: key(id, &uuid),
                uuid,
            },
            None => Known {
                key: id.to_owned(),
                uuid,
            },
        };
        known.push(own);
        if known.len() > MOST {
            // Should it come back it gets the same key again.
            let usual = |one: &Known| one.key == key(id, &one.uuid);
            if let Some(at) = known[..known.len() - 2].iter().position(usual) {
                known.remove(at);
            }
        }
        state.is_new = true;
        is_other
    }

    /// Under what the world that has this id now, or had it last, is noted.
    pub fn key(&self, id: &str) -> String {
        let state = self.state();
        let known = state.worlds.get(id).and_then(|known| known.last());
        known.map_or_else(|| id.to_owned(), |known| known.key.clone())
    }

    /// The id of the world with this key; `None` if another world has it now.
    pub fn id<'a>(&self, key: &'a str) -> Option<&'a str> {
        let id = shown(key);
        (self.key(id) == key).then_some(id)
    }

    /// Why the world with this key, which is not loaded, cannot be changed.
    pub fn missing(&self, key: &str) -> Message {
        let id = shown(key);
        if self.id(key).is_some() {
            return Message::new("history.world-gone").arg(id);
        }
        Message::new("history.world-other").arg(id).arg(command(id))
    }

    /// What the log says once another world has the id.
    pub fn notice(id: &str) -> Problem {
        let what = Message::new("history.world-changed").arg(id);
        Problem::of(FILE, what.arg(command(id)).tone(Tone::Quiet))
    }

    /// Gives the world with this id everything that is noted of the one that had the id before, and
    /// that one what the world has now. `false`: there was no other.
    pub fn take_back(&self, id: &str) -> bool {
        let mut state = self.state();
        let Some([.., before, now]) = state.worlds.get_mut(id).map(Vec::as_mut_slice) else {
            return false;
        };
        std::mem::swap(&mut before.key, &mut now.key);
        state.is_new = true;
        true
    }

    /// Writes what is new. Touches files.
    pub fn save(&self) -> io::Result<()> {
        // Under the lock, so that an older state never replaces a newer one.
        let mut state = self.state();
        if state.is_new {
            files::write(&self.file, &serde_json::to_vec_pretty(&state.worlds)?)?;
            state.is_new = false;
        }
        Ok(())
    }
}

/// The key of any but the first world of an id.
fn key(id: &str, uuid: &str) -> String {
    format!("{id}#{uuid}")
}

/// What brings back the history of the one before.
fn command(id: &str) -> Message {
    Message::text(format!("/souledit takeback {id}")).tone(Tone::Command)
}

/// The id in a key.
fn shown(key: &str) -> &str {
    key.split_once('#').map_or(key, |(id, _)| id)
}

#[cfg(test)]
mod tests {
    use soulkit::testing::folder;

    use super::*;

    const ID: &str = "minecraft:mine";

    #[test]
    fn worlds_of_the_same_name_have_keys_of_their_own() {
        let file = folder("identities").join(FILE);
        let open = || Identities::open(file.clone()).0;
        let worlds = open();
        // As all edits from before are noted.
        assert_eq!(worlds.key(ID), ID);
        assert!(!worlds.loaded(ID, 1));
        assert_eq!((worlds.key(ID).as_str(), worlds.id(ID)), (ID, Some(ID)));

        assert!(worlds.loaded(ID, 2));
        let second = worlds.key(ID);
        assert_ne!(second, ID);
        assert_eq!((worlds.id(ID), worlds.id(&second)), (None, Some(ID)));
        assert_eq!(shown(&second), ID);
        worlds.save().unwrap();

        let worlds = open();
        assert!(!worlds.loaded(ID, 2));
        assert!(worlds.loaded(ID, 1));
        assert_eq!((worlds.id(ID), worlds.id(&second)), (Some(ID), None));
        assert!(worlds.loaded(ID, 2));
        assert_eq!(worlds.key(ID), second);
    }

    #[test]
    fn a_world_can_take_over_what_another_one_had() {
        let worlds = Identities::open(folder("identities-taken").join(FILE)).0;
        worlds.loaded(ID, 1);
        assert!(!worlds.take_back(ID) && !worlds.take_back("minecraft:other"));
        worlds.loaded(ID, 2);
        let second = worlds.key(ID);
        assert!(worlds.take_back(ID));
        assert_eq!(worlds.key(ID), ID);
        // The other one never gets the same key.
        worlds.loaded(ID, 1);
        assert_eq!(worlds.key(ID), second);
        worlds.loaded(ID, 2);
        assert!(worlds.take_back(ID));
        assert_eq!(worlds.key(ID), second);
    }

    #[test]
    fn a_world_that_is_made_anew_all_the_time_leaves_a_short_list() {
        let worlds = Identities::open(folder("identities-many").join(FILE)).0;
        for identity in 1..=300 {
            worlds.loaded(ID, identity);
        }
        let last = worlds.key(ID);
        assert_eq!(worlds.state().worlds[ID].len(), MOST);
        worlds.loaded(ID, 1);
        assert_eq!(worlds.key(ID), ID);
        assert!(worlds.take_back(ID));
        assert_eq!(worlds.key(ID), last);
    }

    #[test]
    fn a_damaged_file_is_put_aside() {
        let folder = folder("identities-damaged");
        std::fs::write(folder.join(FILE), "{").unwrap();
        let (worlds, problem) = Identities::open(folder.join(FILE));
        assert!(problem.is_some() && folder.join("worlds.json.damaged").exists());
        assert!(!worlds.loaded(ID, 1));
        assert_eq!(worlds.key(ID), ID);
    }
}
