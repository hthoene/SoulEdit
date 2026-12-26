//! Which worlds have had a name. Edits and deleted chunks are noted under the id of their world, and
//! a new world can have the id of an old one. So each gets a key: the first world of an id the id
//! itself, as all files from before have it, and every other one `<id>#<uuid>`. What is noted under
//! the key of a world that is not loaded counts as that of a deleted world, and is there again when
//! the world is.
//!
//! A world that comes back under another id is the same one: it takes its keys along, and the next
//! world of the old id gets one of its own.
//!
//! A world whose ground was made anew on purpose is the same one, but what is noted of it no longer
//! fits. It gets another key, `<id>#<uuid>-1`, and the former one again with its former ground.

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
    /// The number under which SoulWorlds keeps the ground this key is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kept: Option<u64>,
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

    /// The world with this id is loaded and has this identity. If it is known under another id, all
    /// that is noted of it comes along, unless the world there `is_open`. Answers what the log says.
    pub fn loaded(
        &self,
        id: &str,
        identity: u128,
        is_open: impl Fn(&str) -> bool,
    ) -> Option<Problem> {
        let mut state = self.state();
        let uuid = uuid::write(identity);
        let known = state.worlds.get(id).map_or(&[][..], Vec::as_slice);
        if known.last().is_some_and(|last| last.uuid == uuid) {
            return None;
        }
        let mut is_other = !known.is_empty();
        let mut shared = None;
        if let Some(at) = known.iter().rposition(|one| one.uuid == uuid) {
            let known = state.worlds.entry(id.to_owned()).or_default();
            known[at..].rotate_left(1);
        } else {
            match bring(&mut state.worlds, id, &uuid, is_open) {
                // It has its history, so nobody needs that of the one before.
                Search::Brought => is_other = false,
                Search::Unknown => begin(&mut state.worlds, id, uuid),
                Search::Taken(by) => {
                    begin(&mut state.worlds, id, uuid);
                    shared = Some(by);
                }
            }
        }
        let known = state.worlds.entry(id.to_owned()).or_default();
        if known.len() > MOST {
            // Should it come back it gets the same key again.
            let usual = |one: &Known| one.key.starts_with(&key(id, &one.uuid));
            if let Some(at) = known[..known.len() - 2].iter().position(usual) {
                known.remove(at);
            }
        }
        state.is_new = true;
        let what = match shared {
            Some(by) => Message::new("history.world-shared").arg(id).arg(by),
            None if is_other => Message::new("history.world-changed")
                .arg(id)
                .arg(command(id)),
            None => return None,
        };
        Some(Problem::of(FILE, what.tone(Tone::Quiet)))
    }

    /// The world with this identity, which had this id, is kept by SoulWorlds under the number
    /// `kept`.
    pub fn put_away(&self, id: &str, identity: u128, kept: Option<u64>) {
        let uuid = uuid::write(identity);
        let mut state = self.state();
        let known = state.worlds.get_mut(id).map(Vec::as_mut_slice);
        let mut known = known.unwrap_or_default().iter_mut();
        if let Some(one) = known.rfind(|one| one.uuid == uuid) {
            one.kept = kept;
            state.is_new = true;
        }
    }

    /// The world with this id and identity has other ground now. SoulWorlds keeps what it had under
    /// the number `kept`; what it has now was kept under the number `back`, or is new.
    pub fn renewed(&self, id: &str, identity: u128, kept: Option<u64>, back: Option<u64>) {
        let uuid = uuid::write(identity);
        let mut state = self.state();
        let next = numbered(&state.worlds, id, &uuid);
        let Some(known) = state.worlds.get_mut(id) else {
            return;
        };
        if known.last().is_none_or(|last| last.uuid != uuid) {
            // Nothing is noted of it.
            return;
        }
        if let Some(last) = known.last_mut() {
            last.kept = kept;
        }
        if !Self::fetch(known, &uuid, back) {
            known.push(Known {
                uuid,
                key: next,
                kept: None,
            });
        }
        state.is_new = true;
    }

    /// The world with this id and identity is there again as it was kept under the number `back`,
    /// perhaps under another id than before. It may be closed.
    pub fn restored(
        &self,
        id: &str,
        identity: u128,
        back: Option<u64>,
        is_open: impl Fn(&str) -> bool,
    ) {
        let uuid = uuid::write(identity);
        let mut state = self.state();
        let has = |known: &Vec<Known>| known.iter().any(|one| one.uuid == uuid);
        if !state.worlds.get(id).is_some_and(has)
            && matches!(
                bring(&mut state.worlds, id, &uuid, is_open),
                Search::Brought
            )
        {
            state.is_new = true;
        }
        let known = state.worlds.get_mut(id);
        if known.is_some_and(|known| Self::fetch(known, &uuid, back)) {
            state.is_new = true;
        }
    }

    /// What was noted of this ground counts again. `false`: nothing says which that is.
    fn fetch(known: &mut Vec<Known>, uuid: &str, back: Option<u64>) -> bool {
        let is_it = |one: &Known| back.is_some() && one.kept == back && one.uuid == uuid;
        let Some(at) = known.iter().position(is_it) else {
            return false;
        };
        let one = known.remove(at);
        known.push(Known { kept: None, ..one });
        true
    }

    /// Under what the world that has this id now, or had it last, is noted.
    pub fn key(&self, id: &str) -> String {
        current(&self.state().worlds, id)
    }

    /// The id of the world with this key; `None` if another world has it now.
    pub fn id(&self, key: &str) -> Option<String> {
        let state = self.state();
        let id = place(&state.worlds, key);
        (current(&state.worlds, id) == key).then(|| id.to_owned())
    }

    /// Why the world with this key, which is not loaded, cannot be changed.
    pub fn missing(&self, key: &str) -> Message {
        let state = self.state();
        let id = place(&state.worlds, key);
        if current(&state.worlds, id) == key {
            return Message::new("history.world-gone").arg(id);
        }
        Message::new("history.world-other").arg(id).arg(command(id))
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

/// What has become of the search for a world under other ids.
enum Search {
    Unknown,
    Brought,
    /// The world with this id has the same identity and keeps what is noted.
    Taken(String),
}

/// Moves all that is noted of a world under another id to this one, as its present world. The keys
/// stay as they are, so no history is touched. If several ids have the identity, nobody can tell
/// whose history it is.
fn bring(worlds: &mut Worlds, id: &str, uuid: &str, is_open: impl Fn(&str) -> bool) -> Search {
    let has = |known: &[Known]| known.iter().any(|one| one.uuid == uuid);
    let others = worlds
        .iter()
        .filter(|(other, known)| *other != id && has(known));
    let others: Vec<_> = others.map(|(other, _)| other.clone()).collect();
    let is_there = |other: &&String| {
        let last = worlds[*other].last();
        last.is_some_and(|last| last.uuid == uuid) && is_open(other)
    };
    let from = match (others.iter().find(is_there), &*others) {
        (None, []) => return Search::Unknown,
        (None, [from]) => from,
        (Some(by), _) | (None, [by, ..]) => return Search::Taken(by.clone()),
    };
    let Some(known) = worlds.get_mut(from) else {
        return Search::Unknown;
    };
    let own: Vec<_> = known.extract_if(.., |one| one.uuid == uuid).collect();
    if known.is_empty() {
        worlds.remove(from);
    }
    worlds.entry(id.to_owned()).or_default().extend(own);
    Search::Brought
}

/// Notes a world of which nothing is known as the present one of its id.
fn begin(worlds: &mut Worlds, id: &str, uuid: String) {
    let is_first = worlds.get(id).is_none_or(Vec::is_empty);
    let usual = key(id, &uuid);
    let key = if is_first && holder(worlds, id).is_none() {
        id.to_owned()
    } else if holder(worlds, &usual).is_none() {
        usual
    } else {
        numbered(worlds, id, &uuid)
    };
    let known = worlds.entry(id.to_owned()).or_default();
    known.push(Known {
        uuid,
        key,
        kept: None,
    });
}

/// The next key with a number. Worlds that have another id now count, too.
fn numbered(worlds: &Worlds, id: &str, uuid: &str) -> String {
    let start = format!("{}-", key(id, uuid));
    let keys = worlds.values().flatten().map(|one| &one.key);
    let numbers = keys.filter_map(|key| key.strip_prefix(&start)?.parse::<u32>().ok());
    format!("{start}{}", numbers.max().unwrap_or_default() + 1)
}

/// The id under which the world with this key is known.
fn holder<'a>(worlds: &'a Worlds, key: &str) -> Option<&'a str> {
    let mut all = worlds.iter();
    let (id, _) = all.find(|(_, known)| known.iter().any(|one| one.key == key))?;
    Some(id)
}

/// The same, or the id in the key if no world has it.
fn place<'a>(worlds: &'a Worlds, key: &'a str) -> &'a str {
    holder(worlds, key).unwrap_or_else(|| shown(key))
}

/// The key of the world that has this id now, or had it last.
fn current(worlds: &Worlds, id: &str) -> String {
    match worlds.get(id).and_then(|known| known.last()) {
        Some(known) => known.key.clone(),
        None if holder(worlds, id).is_none() => id.to_owned(),
        // The key went with its world to another id.
        None => format!("{id}#"),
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
    const HALL: &str = "minecraft:hall";

    /// Whether the log says something, while no other world is open.
    fn loaded(worlds: &Identities, id: &str, identity: u128) -> bool {
        worlds.loaded(id, identity, |_| false).is_some()
    }

    #[test]
    fn a_world_takes_its_history_to_another_name_and_back() {
        let file = folder("identities-moved").join(FILE);
        let worlds = Identities::open(file.clone()).0;
        loaded(&worlds, ID, 1);
        assert!(!loaded(&worlds, HALL, 1));
        assert_eq!(
            (&*worlds.key(HALL), worlds.id(ID).as_deref()),
            (ID, Some(HALL))
        );
        assert_ne!(worlds.key(ID), ID);
        worlds.save().unwrap();
        // The next world of the old name has a key of its own, whoever opens first.
        let worlds = Identities::open(file).0;
        loaded(&worlds, ID, 2);
        let second = worlds.key(ID);
        assert_ne!(second, ID);
        assert_eq!(worlds.id(&second).as_deref(), Some(ID));
        assert!(!loaded(&worlds, HALL, 1));
        assert_eq!(worlds.id(ID).as_deref(), Some(HALL));
        // Back in the place of the second one, and once more the other way by hand.
        assert!(!loaded(&worlds, ID, 1));
        assert_eq!((&*worlds.key(ID), worlds.id(&second)), (ID, None));
        assert!(worlds.take_back(ID));
        assert_eq!(worlds.key(ID), second);
    }

    #[test]
    fn two_open_worlds_never_share_a_history() {
        let worlds = Identities::open(folder("identities-shared").join(FILE)).0;
        loaded(&worlds, ID, 1);
        assert!(worlds.loaded(HALL, 1, |id| id == ID).is_some());
        assert_eq!((&*worlds.key(ID), &*worlds.key(HALL)), (ID, HALL));
        // It is said once, and later nobody can tell whose history a third one has.
        assert!(!loaded(&worlds, HALL, 1) && !loaded(&worlds, ID, 1));
        assert!(loaded(&worlds, "minecraft:third", 1));
        assert_eq!(worlds.key("minecraft:third"), "minecraft:third");
    }

    #[test]
    fn a_kept_ground_is_known_under_another_name() {
        let worlds = Identities::open(folder("identities-kept").join(FILE)).0;
        loaded(&worlds, ID, 1);
        worlds.renewed(ID, 1, Some(4), None);
        let second = worlds.key(ID);
        worlds.put_away(ID, 1, Some(5));
        // The former ground, before anybody opens it.
        worlds.restored(HALL, 1, Some(4), |_| false);
        assert!(!loaded(&worlds, HALL, 1));
        assert_eq!(worlds.key(HALL), ID);
        worlds.put_away(HALL, 1, Some(6));
        worlds.restored(ID, 1, Some(5), |_| false);
        assert_eq!(worlds.key(ID), second);
        // Ground that is new after that has no key from before.
        worlds.renewed(ID, 1, Some(7), None);
        assert!(![ID, &second].contains(&&*worlds.key(ID)));
    }

    #[test]
    fn worlds_of_the_same_name_have_keys_of_their_own() {
        let file = folder("identities").join(FILE);
        let open = || Identities::open(file.clone()).0;
        let worlds = open();
        // As all edits from before are noted.
        assert_eq!(worlds.key(ID), ID);
        assert!(!loaded(&worlds, ID, 1));
        assert_eq!(
            (worlds.key(ID).as_str(), worlds.id(ID).as_deref()),
            (ID, Some(ID))
        );

        assert!(loaded(&worlds, ID, 2));
        let second = worlds.key(ID);
        assert_ne!(second, ID);
        assert_eq!(
            (worlds.id(ID).as_deref(), worlds.id(&second).as_deref()),
            (None, Some(ID))
        );
        assert_eq!(shown(&second), ID);
        worlds.save().unwrap();

        let worlds = open();
        assert!(!loaded(&worlds, ID, 2));
        assert!(loaded(&worlds, ID, 1));
        assert_eq!(
            (worlds.id(ID).as_deref(), worlds.id(&second).as_deref()),
            (Some(ID), None)
        );
        assert!(loaded(&worlds, ID, 2));
        assert_eq!(worlds.key(ID), second);
    }

    #[test]
    fn a_world_can_take_over_what_another_one_had() {
        let worlds = Identities::open(folder("identities-taken").join(FILE)).0;
        loaded(&worlds, ID, 1);
        assert!(!worlds.take_back(ID) && !worlds.take_back("minecraft:other"));
        loaded(&worlds, ID, 2);
        let second = worlds.key(ID);
        assert!(worlds.take_back(ID));
        assert_eq!(worlds.key(ID), ID);
        // The other one never gets the same key.
        loaded(&worlds, ID, 1);
        assert_eq!(worlds.key(ID), second);
        loaded(&worlds, ID, 2);
        assert!(worlds.take_back(ID));
        assert_eq!(worlds.key(ID), second);
    }

    #[test]
    fn new_ground_has_a_history_of_its_own() {
        let file = folder("identities-ground").join(FILE);
        let worlds = Identities::open(file.clone()).0;
        loaded(&worlds, ID, 1);
        worlds.renewed(ID, 1, Some(4), None);
        let second = worlds.key(ID);
        assert_ne!(second, ID);
        worlds.save().unwrap();
        // Still so after a restart, and after another world.
        let worlds = Identities::open(file).0;
        loaded(&worlds, ID, 2);
        loaded(&worlds, ID, 1);
        assert_eq!(worlds.key(ID), second);
        // The ground from before is back, then the later one, then one nobody knows.
        worlds.renewed(ID, 1, Some(5), Some(4));
        assert_eq!(worlds.key(ID), ID);
        worlds.restored(ID, 1, Some(5), |_| false);
        assert_eq!(worlds.key(ID), second);
        worlds.renewed(ID, 1, None, Some(9));
        assert!(![ID, &second].contains(&&*worlds.key(ID)));
        assert_eq!(shown(&worlds.key(ID)), ID);
    }

    #[test]
    fn a_world_that_is_made_anew_all_the_time_leaves_a_short_list() {
        let worlds = Identities::open(folder("identities-many").join(FILE)).0;
        for identity in 1..=300 {
            loaded(&worlds, ID, identity);
        }
        let last = worlds.key(ID);
        assert_eq!(worlds.state().worlds[ID].len(), MOST);
        loaded(&worlds, ID, 1);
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
        assert!(!loaded(&worlds, ID, 1));
        assert_eq!(worlds.key(ID), ID);
    }
}
