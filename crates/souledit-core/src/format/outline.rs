//! The small values of a file: sizes, versions, and what else there is.

use std::collections::HashMap;

use super::load::Source;
use super::{FormatError, PIECE};
use crate::common::nbt::{Event, Numbers, Tag};

/// As many numbers of a list as are kept.
const FIRST: usize = 4;
/// As many values of a compound as are kept; palettes have more.
const MOST_VALUES: u32 = 64;
/// As many compounds, lists and arrays in a compound as are kept.
const MOST_CONTAINERS: u32 = 1024;
/// As many entries as are kept altogether.
const MOST_KEPT: usize = 1 << 15;
/// What lies in more containers than this is left out.
const MOST_DEPTH: usize = 4;
/// Values with longer names are left out.
const LONGEST_NAME: usize = 64;

/// What a file consists of, without large values. Values are named by their path, such as
/// `Schematic/Width`; the outermost compound is not part of it. A container whose name is too long
/// or cannot be part of a path is named by its place in the compound around it, such as `#3`.
#[derive(Debug, Default)]
pub struct Outline {
    found: HashMap<Box<str>, Found>,
    /// The entries so far of the outermost compound.
    outermost: Entries,
    /// The containers that are open.
    open: Vec<Open>,
    /// Their names.
    path: String,
    /// So many containers are open around the one that is left out.
    left_out: Option<usize>,
}

/// How many entries a compound has had so far.
#[derive(Clone, Copy, Debug, Default)]
struct Entries {
    values: u32,
    containers: u32,
}

#[derive(Debug)]
struct Open {
    entries: Entries,
    is_list: bool,
    /// The length of the path outside of it.
    outside: usize,
}

#[derive(Debug, PartialEq)]
enum Found {
    Number(i64),
    /// A list or an array with its first numbers.
    List(u32, Vec<i64>),
    /// A compound with its place in the compound around it, counted from 1.
    Compound(u32),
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

    /// The compounds in a compound: the place of each among all entries there, counted from 1, and
    /// its path. In the order of the file.
    pub fn compounds(&self, path: &str) -> Vec<(u32, &str)> {
        let within = |known: &str| {
            let name = known.strip_prefix(path).and_then(|n| n.strip_prefix('/'));
            name.is_some_and(|name| !name.contains('/'))
        };
        let found = self.found.iter().filter_map(|(known, found)| match found {
            Found::Compound(place) if within(known) => Some((*place, &**known)),
            _ => None,
        });
        let mut found: Vec<_> = found.collect();
        found.sort_unstable();
        found
    }

    /// Takes the next few events; `true` when the file is over.
    pub(super) fn step(&mut self, stream: &mut Source) -> Result<bool, FormatError> {
        let end = stream.position() + PIECE as u64;
        while stream.position() < end {
            if !stream.skip(PIECE as u64)? {
                return Ok(false);
            }
            let Some(event) = stream.next_event()? else {
                stream.finish()?;
                return Ok(true);
            };
            match event {
                Event::End => self.close(stream),
                Event::Compound(name) => self.enter(&name, None, stream),
                Event::List { name, length } => self.enter(&name, Some(length), stream),
                Event::Numbers { name, numbers } => {
                    if let Some(place) = self.count(true)
                        && !self.is_in_list()
                    {
                        let list = Found::List(numbers.length, first_of(numbers, stream)?);
                        self.keep(&self.path_of(&name, place), list);
                    }
                }
                Event::Value(name, value) => {
                    if self.count(false).is_some() {
                        self.value(&name, Found::of(&value));
                    }
                }
            }
        }
        Ok(false)
    }

    fn is_in_list(&self) -> bool {
        self.open.last().is_some_and(|open| open.is_list)
    }

    /// Counts an entry of the innermost container and answers its place there; `None` if it is not
    /// kept.
    fn count(&mut self, is_container: bool) -> Option<u32> {
        let depth = self.open.len();
        let entries = match self.open.last_mut() {
            Some(open) => &mut open.entries,
            None => &mut self.outermost,
        };
        let (count, most) = if is_container {
            (&mut entries.containers, MOST_CONTAINERS)
        } else {
            (&mut entries.values, MOST_VALUES)
        };
        *count = count.saturating_add(1);
        let is_kept = *count <= most
            && depth <= MOST_DEPTH
            && self.left_out.is_none()
            && self.found.len() < MOST_KEPT;
        let place = entries.values.saturating_add(entries.containers);
        is_kept.then_some(place)
    }

    /// The path of a container.
    fn path_of(&self, name: &str, place: u32) -> String {
        let mut path = self.path.clone();
        if !path.is_empty() {
            path.push('/');
        }
        let outside = path.len();
        path.push_str(name);
        let is_odd = name.is_empty()
            || name.len() > LONGEST_NAME
            || name.starts_with('#')
            || name.contains('/');
        if is_odd || self.found.contains_key(&*path) {
            path.truncate(outside);
            path.push('#');
            path.push_str(&place.to_string());
        }
        path
    }

    /// Begins a compound or a list of this length.
    fn enter(&mut self, name: &str, length: Option<u32>, stream: &mut Source) {
        // There can be millions of containers in a list, and none has a name.
        let is_in_list = self.is_in_list();
        let place = self.count(true).filter(|_| !is_in_list);
        let outside = self.path.len();
        if let Some(place) = place {
            let path = self.path_of(name, place);
            let found = length.map_or(Found::Compound(place), |n| Found::List(n, Vec::new()));
            self.keep(&path, found);
            self.path = path;
        } else if self.left_out.is_none() {
            self.left_out = Some(self.open.len());
            stream.be_quiet(true);
        }
        self.open.push(Open {
            entries: Entries::default(),
            is_list: length.is_some(),
            outside,
        });
    }

    fn close(&mut self, stream: &mut Source) {
        if let Some(closed) = self.open.pop() {
            self.path.truncate(closed.outside);
        }
        if self.left_out == Some(self.open.len()) {
            self.left_out = None;
            stream.be_quiet(false);
        }
    }

    /// Takes a value of a compound or a list.
    fn value(&mut self, name: &str, value: Found) {
        if self.is_in_list() {
            if let (Some(Found::List(_, first)), Found::Number(number)) =
                (self.found.get_mut(&*self.path), value)
                && first.len() < FIRST
            {
                first.push(number);
            }
        } else if !name.is_empty() && name.len() <= LONGEST_NAME {
            let path = if self.path.is_empty() {
                name.to_owned()
            } else {
                format!("{}/{name}", self.path)
            };
            self.keep(&path, value);
        }
    }

    fn keep(&mut self, path: &str, found: Found) {
        self.found.insert(path.into(), found);
    }
}
