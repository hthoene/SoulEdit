//! The names in a file and what they are on this server.

use super::FormatError;
use super::filling::NOTHING;
use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::harmless;
use crate::common::nbt::{Compound, Tag};
use crate::common::state::{StateId, StateTable};
use crate::upgrade::Origin;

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
    Told,
}

/// What blocks have that is not as it was in the file.
#[derive(Debug, Default)]
pub struct Strange {
    /// Names nobody knows here, at most ten.
    pub unknown: Vec<String>,
    /// How many there are.
    pub unknown_count: u32,
    /// Whether a block has a number without a name.
    pub is_damaged: bool,
    /// How many blocks have lost their data because it could run commands.
    pub with_commands: u64,
}

impl<T> Entry<T> {
    fn new(known: Option<T>, name: &str) -> Self {
        let told = || harmless(name).chars().take(LONGEST_TOLD).collect();
        known.map_or_else(|| Self::Unknown(told()), Self::Known)
    }
}

impl<T> Default for Palette<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl Strange {
    /// Notes a name that nobody knows here.
    pub fn tell(&mut self, name: &str) {
        self.unknown_count += 1;
        if self.unknown.len() < MOST_TOLD {
            self.unknown.push(name.to_owned());
        }
    }
}

impl<T: Copy> Palette<T> {
    /// Gives a known value the next number and answers it.
    pub fn add(&mut self, value: T) -> Result<u16, FormatError> {
        let number = u16::try_from(self.entries.len()).map_err(|_| FormatError::Damaged)?;
        self.put(number.into(), Entry::Known(value))?;
        Ok(number)
    }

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
            Entry::Unknown(name) => strange.tell(&name),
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
        origin: &Origin,
        states: &StateTable,
    ) -> Result<(), FormatError> {
        self.put(number, Entry::new(origin.state(text, states), text))
    }
}

impl Palette<BiomeId> {
    /// Names the number of a biome.
    pub fn name(
        &mut self,
        number: i64,
        text: &str,
        origin: &Origin,
        biomes: &BiomeTable,
    ) -> Result<(), FormatError> {
        self.put(number, Entry::new(origin.biome(text, biomes), text))
    }
}

/// The text of a block state that a file keeps like the game: a compound with `Name` and
/// `Properties`.
pub fn state_text(state: &Compound) -> Result<String, FormatError> {
    let Some(Tag::String(name)) = state.get("Name") else {
        return Err(FormatError::Damaged);
    };
    let mut text = name.clone();
    if let Some(Tag::Compound(properties)) = state.get("Properties") {
        let mut open = '[';
        for (key, value) in properties.iter() {
            let Tag::String(value) = value else {
                return Err(FormatError::Damaged);
            };
            text.push(open);
            text.push_str(key);
            text.push('=');
            text.push_str(value);
            open = ',';
        }
        if open == ',' {
            text.push(']');
        }
    }
    Ok(text)
}
