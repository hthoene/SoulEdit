//! The small values of a file: sizes, versions, and what else there is.

use std::collections::HashMap;

use super::load::Source;
use super::{FormatError, PIECE};
use crate::common::nbt::{Event, Tag};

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
}

#[derive(Debug, PartialEq)]
enum Found {
    Number(i64),
    /// A list or an array with its first numbers.
    List(u32, Vec<i64>),
    Other,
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
                let [x, y, z] = numbers[..].try_into().ok()?;
                Some([
                    i32::try_from::<i64>(x).ok()?,
                    i32::try_from(y).ok()?,
                    i32::try_from(z).ok()?,
                ])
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
            let path = stream.path().len();
            let Some(event) = stream.next()? else {
                stream.finish()?;
                return Ok(true);
            };
            if event == Event::End {
                self.entries.pop();
                continue;
            }
            let is_kept = self.count();
            let (name, found) = match event {
                Event::Compound(name) => (name, Found::Other),
                Event::List { name, length } => (name, Found::List(length, Vec::new())),
                Event::Numbers { name, numbers } => {
                    let mut first = Vec::new();
                    let mut number = [0; 8];
                    let size = usize::from(numbers.size);
                    while is_kept && first.len() < FIRST {
                        if stream.read(&mut number[..size])? < size {
                            break;
                        }
                        first.push(match size {
                            1 => i64::from(number[0].cast_signed()),
                            4 => i64::from(i32::from_be_bytes([
                                number[0], number[1], number[2], number[3],
                            ])),
                            _ => i64::from_be_bytes(number),
                        });
                    }
                    (name, Found::List(numbers.length, first))
                }
                Event::Value(name, value) => {
                    let number = match value {
                        Tag::Byte(n) => Found::Number(n.into()),
                        Tag::Short(n) => Found::Number(n.into()),
                        Tag::Int(n) => Found::Number(n.into()),
                        Tag::Long(n) => Found::Number(n),
                        _ => Found::Other,
                    };
                    (name, number)
                }
                Event::End => continue,
            };
            // A container is part of the path by now.
            let is_container = stream.path().len() > path || matches!(found, Found::Other);
            let outside = stream.path().get(..path).unwrap_or_default();
            if is_kept && name.len() <= LONGEST_NAME {
                self.keep(outside, &name, found);
            }
            if is_container && stream.path().len() != path {
                self.entries.push(0);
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
