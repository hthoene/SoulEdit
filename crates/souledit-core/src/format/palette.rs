//! The names in a file and what they are on this server.

use super::filling::NOTHING;
use super::{FormatError, Outdated};
use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::state::{Block, DataVersion, StateId, StateTable};

/// Names that stood for something else before a version: its number and the name.
const CHANGED: [(DataVersion, &str); 2] = [
    // Since then the smooth one has a name of its own.
    (DataVersion(1952), "minecraft:stone_slab"),
    // A wire without connections was a cross, now it is a dot.
    (DataVersion(2566), "minecraft:redstone_wire"),
];
/// As many names as are kept to be told.
const MOST_TOLD: usize = 10;
/// Longer names are cut.
const LONGEST_TOLD: usize = 100;

/// The numbers of a file with what they stand for.
#[derive(Debug)]
pub struct Palette<T> {
    entries: Vec<Entry<T>>,
}

#[derive(Debug)]
enum Entry<T> {
    /// The file does not name the number.
    Missing,
    Known(T),
    /// A name this server does not know. Told once a block has it.
    Unknown(Box<str>),
    /// A name that may mean something else by now. Told as well.
    Outdated(Box<str>),
    Told,
}

/// What blocks have that is not as it was in the file.
#[derive(Debug, Default)]
pub struct Strange {
    /// Names nobody knows here, at most ten.
    pub unknown: Vec<String>,
    /// How many there are.
    pub unknown_count: u32,
    /// Names of an older version, at most ten.
    pub outdated: Vec<String>,
    /// Whether a block has a number without a name.
    pub is_damaged: bool,
}

/// Which names a version of the game knows.
#[derive(Clone, Copy, Debug)]
pub struct Age {
    /// The version of the file.
    pub file: DataVersion,
    /// The version of the server.
    pub server: DataVersion,
}

impl Age {
    /// Whether the file is older than the server.
    pub fn is_older(self) -> bool {
        self.file < self.server
    }

    /// What a name is that the server does not know.
    fn unknown<T>(self, name: &str) -> Entry<T> {
        let told = name.chars().take(LONGEST_TOLD).collect();
        let is_of_game = !name.contains(':') || name.starts_with("minecraft:");
        if self.is_older() && is_of_game {
            Entry::Outdated(told)
        } else {
            Entry::Unknown(told)
        }
    }

    fn state(self, text: &str, states: &StateTable) -> Entry<StateId> {
        let Ok(state) = states.parse(text) else {
            return self.unknown(text);
        };
        let name = states.block_of(state).map(Block::name);
        let is_other = |&(since, changed): &(_, _)| self.file < since && name == Some(changed);
        if self.is_older() && CHANGED.iter().any(is_other) {
            return self.unknown(text);
        }
        Entry::Known(state)
    }
}

impl<T> Default for Palette<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<T: Copy> Palette<T> {
    fn put(&mut self, number: i64, entry: Entry<T>) -> Result<(), FormatError> {
        let place = u16::try_from(number).ok().filter(|&n| n != NOTHING);
        let place = usize::from(place.ok_or(FormatError::Damaged)?);
        if place >= self.entries.len() {
            self.entries.resize_with(place + 1, || Entry::Missing);
        }
        self.entries[place] = entry;
        Ok(())
    }

    /// Whether there is no name.
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// What a number stands for, `instead` for one without a known name.
    pub fn find(&mut self, number: u16, instead: T, strange: &mut Strange) -> T {
        let Some(entry) = self.entries.get_mut(usize::from(number)) else {
            strange.is_damaged = true;
            return instead;
        };
        if let Entry::Known(value) = entry {
            return *value;
        }
        match std::mem::replace(entry, Entry::Told) {
            Entry::Unknown(name) => {
                strange.unknown_count += 1;
                tell(&mut strange.unknown, &name);
            }
            Entry::Outdated(name) => tell(&mut strange.outdated, &name),
            Entry::Missing => strange.is_damaged = true,
            Entry::Known(_) | Entry::Told => {}
        }
        instead
    }
}

impl Palette<StateId> {
    /// Names the number of a block state.
    pub fn name(
        &mut self,
        number: i64,
        text: &str,
        age: Age,
        states: &StateTable,
    ) -> Result<(), FormatError> {
        self.put(number, age.state(text, states))
    }
}

impl Palette<BiomeId> {
    /// Names the number of a biome.
    pub fn name(
        &mut self,
        number: i64,
        text: &str,
        age: Age,
        biomes: &BiomeTable,
    ) -> Result<(), FormatError> {
        let known = biomes.find(text).map(Entry::Known);
        self.put(number, known.unwrap_or_else(|| age.unknown(text)))
    }
}

impl Strange {
    /// What has to be upgraded, if there is anything.
    pub fn outdated(&self, version: DataVersion, block_entities: u64) -> Option<Outdated> {
        let is_outdated = !self.outdated.is_empty() || block_entities > 0;
        is_outdated.then(|| Outdated {
            version,
            names: self.outdated.clone(),
            block_entities,
        })
    }
}

fn tell(list: &mut Vec<String>, name: &str) {
    if list.len() < MOST_TOLD {
        list.push(name.to_owned());
    }
}
