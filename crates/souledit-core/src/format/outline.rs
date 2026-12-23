//! The small values of a file: sizes, versions, and what else there is.

use std::collections::HashMap;

use super::load::Source;
use super::{FormatError, PIECE};
use crate::common::nbt::{Event, Numbers, Tag};

/// As many numbers of a list as are kept.
const FIRST: usize = 4;
/// As many entries of a compound as are kept; palettes have more.
const MOST_ENTRIES: u32 = 64;
/// Containers inside more others than this are left out.
const MOST_DEPTH: usize = 4;
/// Longer names are left out.
const LONGEST_NAME: usize = 64;

/// What a file consists of, without large values. Values are named by their path, such as
/// `Schematic/Width`; the outermost compound is not part of it.
#[derive(Debug, Default)]
pub struct Outline {
    found: HashMap<Box<str>, Found>,
    /// The entries so far of the containers that are open.
    entries: Vec<u32>,
    /// So many containers are open around the entry of a list that is left out.
    left_out: Option<usize>,
}

#[derive(Debug, PartialEq)]
enum Found {
    Number(i64),
    /// A list or an array with its first numbers.
    List(u32, Vec<i64>),
    Other,
}

impl Found {
    fn of(value: &Tag) -> Self {
        Self::Number(match *value {
            Tag::Byte(number) => number.into(),
            Tag::Short(number) => number.into(),
            Tag::Int(number) => number.into(),
            Tag::Long(number) => number,
            _ => return Self::Other,
        })
    }
}

/// The first numbers of an array.
fn first_of(numbers: Numbers, stream: &mut Source) -> Result<Vec<i64>, FormatError> {
    let mut first = Vec::new();
    let mut bytes = [0; 8];
    let size = usize::from(numbers.size);
    while first.len() < FIRST && stream.read(&mut bytes[..size])? == size {
        // The bytes of a smaller number stand in front, the largest first.
        let shift = 64 - 8 * u32::from(numbers.size);
        first.push(i64::from_be_bytes(bytes) >> shift);
    }
    Ok(first)
}

impl Outline {
    /// Whether there is something with this path.
    pub fn has(&self, path: &str) -> bool {
        self.found.contains_key(path)
    }

    /// A whole number.
    pub fn number(&self, path: &str) -> Option<i64> {
        match self.found.get(path)? {
            Found::Number(number) => Some(*number),
            _ => None,
        }
    }

    /// A whole number of 32 bits.
    pub fn int(&self, path: &str) -> Option<i32> {
        i32::try_from(self.number(path)?).ok()
    }

    /// Three numbers in a list or an array.
    pub fn three(&self, path: &str) -> Option<[i32; 3]> {
        match self.found.get(path)? {
            Found::List(3, numbers) => {
                let mut three = [0; 3];
                for (into, &number) in three.iter_mut().zip(numbers) {
                    *into = i32::try_from(number).ok()?;
                }
                (numbers.len() == 3).then_some(three)
            }
            _ => None,
        }
    }

    /// How long a list or an array is, 0 if there is none.
    pub fn length(&self, path: &str) -> u64 {
        match self.found.get(path) {
            Some(Found::List(length, _)) => (*length).into(),
            _ => 0,
        }
    }

    /// Takes the next few events; `true` when the file is over.
    pub(super) fn step(&mut self, stream: &mut Source) -> Result<bool, FormatError> {
        let end = stream.position() + PIECE as u64;
        while stream.position() < end {
            if !stream.skip(PIECE as u64)? {
                return Ok(false);
            }
            let outside = stream.path().len();
            let Some(event) = stream.next_event()? else {
                stream.finish()?;
                return Ok(true);
            };
            if event == Event::End {
                self.entries.pop();
                if self.left_out == Some(self.entries.len()) {
                    self.left_out = None;
                    stream.be_quiet(false);
                }
                continue;
            }
            let is_kept = self.count() && self.left_out.is_none();
            let (name, found) = match event {
                Event::End => continue,
                Event::Compound(name) => {
                    // An entry of a list has no name. There can be millions of them.
                    if name.is_empty() && self.left_out.is_none() {
                        self.left_out = Some(self.entries.len());
                        stream.be_quiet(true);
                    }
                    self.entries.push(0);
                    (name, Found::Other)
                }
                Event::List { name, length } => {
                    self.entries.push(0);
                    (name, Found::List(length, Vec::new()))
                }
                Event::Numbers { name, numbers } => {
                    let first = if is_kept {
                        first_of(numbers, stream)?
                    } else {
                        Vec::new()
                    };
                    (name, Found::List(numbers.length, first))
                }
                Event::Value(name, value) => (name, Found::of(&value)),
            };
            if is_kept && name.len() <= LONGEST_NAME {
                let path = stream.path().get(..outside).unwrap_or_default();
                self.keep(path, &name, found);
            }
        }
        Ok(false)
    }

    /// Counts an entry of the innermost container; `false` if it is one too many.
    fn count(&mut self) -> bool {
        let depth = self.entries.len();
        let Some(count) = self.entries.last_mut() else {
            return true;
        };
        *count = count.saturating_add(1);
        depth <= MOST_DEPTH && *count <= MOST_ENTRIES
    }

    fn keep(&mut self, path: &str, name: &str, found: Found) {
        if name.is_empty() {
            // A value of a list.
            if let (Some(Found::List(_, first)), Found::Number(number)) =
                (self.found.get_mut(path), found)
                && first.len() < FIRST
            {
                first.push(number);
            }
            return;
        }
        let path = if path.is_empty() {
            name.into()
        } else {
            format!("{path}/{name}").into()
        };
        self.found.insert(path, found);
    }
}
