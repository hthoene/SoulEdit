//! Colours of blocks that somebody has measured, read from the table `scripts/block-colors.py`
//! writes:
//!
//! ```text
//! souledit-block-colors 1
//! version 5141 26.4.1
//! blocks 372
//! 7f8081 25 stone
//! ```
//!
//! Each line behind the first three has a colour, how uneven the block looks among all measured
//! ones, from 0 to 100, and its name. Empty lines and those that begin with `#` say nothing.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use super::{Color, DataVersion, StateTable};

const HEAD: &str = "souledit-block-colors 1";

/// How a block looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Its mean colour.
    pub color: Color,
    /// How uneven it is, from 0 for the plainest block to 100.
    pub unevenness: u8,
}

/// How the blocks of one version of the game look, as far as they are measured.
#[derive(Clone, Debug)]
pub struct Measured {
    version: DataVersion,
    game: Box<str>,
    looks: HashMap<Box<str>, Look>,
}

/// What is wrong in a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableFault {
    /// It does not begin as a table does; nothing of it is used.
    NoTable,
    /// This line is none of a table.
    Line(usize),
    /// This line has a block that an earlier one has.
    Twice(usize, String),
    /// There are not as many blocks as it says.
    Count {
        /// So many it says.
        told: usize,
        /// So many lines there are.
        found: usize,
    },
}

impl Measured {
    /// Reads a table. What is right in it counts, whatever else is wrong.
    pub fn read(text: &str) -> Result<(Self, Vec<TableFault>), TableFault> {
        let mut lines = (1..).zip(text.lines().map(str::trim));
        let mut head = |name: &str| {
            let (_, line) = lines.next()?;
            line.strip_prefix(name).map(str::trim)
        };
        let mut read_head = || {
            head(HEAD).filter(|rest| rest.is_empty())?;
            let (version, game) = head("version ")?.split_once(' ')?;
            let blocks = head("blocks ")?.parse::<usize>().ok()?;
            Some((DataVersion(version.parse().ok()?), game.into(), blocks))
        };
        let (version, game, told) = read_head().ok_or(TableFault::NoTable)?;

        let (mut looks, mut faults, mut found) = (HashMap::new(), Vec::new(), 0);
        for (number, line) in lines {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            found += 1;
            match row(line).map(|(name, look)| (looks.entry(name), look)) {
                None => faults.push(TableFault::Line(number)),
                Some((Entry::Occupied(old), _)) => {
                    faults.push(TableFault::Twice(number, old.key().to_string()));
                }
                Some((Entry::Vacant(free), look)) => {
                    free.insert(look);
                }
            }
        }
        if told != found {
            faults.push(TableFault::Count { told, found });
        }
        let measured = Self {
            version,
            game,
            looks,
        };
        Ok((measured, faults))
    }

    /// The version of the game it was made for, as players know it.
    pub fn game(&self) -> &str {
        &self.game
    }

    /// Whether it was made for the version of the game this server has.
    pub fn is_for(&self, table: &StateTable) -> bool {
        self.version == table.data_version()
    }

    /// The look of a block, by its name with namespace.
    pub fn look(&self, name: &str) -> Option<Look> {
        self.looks.get(name).copied()
    }

    /// The names it has, in no particular order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.looks.keys().map(AsRef::as_ref)
    }
}

fn row(line: &str) -> Option<(Box<str>, Look)> {
    let mut words = line.split_ascii_whitespace();
    let (color, unevenness, name) = (words.next()?, words.next()?, words.next()?);
    let is_color = color.len() == 6 && color.bytes().all(|c| c.is_ascii_hexdigit());
    let is_name = name
        .bytes()
        .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'/' | b':'));
    let unevenness = unevenness.parse().ok().filter(|&share: &u8| share <= 100)?;
    if !is_color || !is_name || words.next().is_some() {
        return None;
    }
    let name = if name.contains(':') {
        name.into()
    } else {
        format!("minecraft:{name}").into()
    };
    let color = Color::rgb(u32::from_str_radix(color, 16).ok()?);
    Some((name, Look { color, unevenness }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::random::PositionRandom;

    const TABLE: &str = "souledit-block-colors 1\r\nversion 7 1.2.3\r\nblocks 2\r\n\r\n# ours\r\n\
                         102030 0 stone\r\nffffff 100 mod:lamp\r\n";

    #[test]
    fn what_is_right_in_a_table_counts() {
        let (table, faults) = Measured::read(TABLE).unwrap();
        assert_eq!((table.game(), faults), ("1.2.3", vec![]));
        let stone = Look {
            color: Color::rgb(0x10_2030),
            unevenness: 0,
        };
        assert_eq!(table.look("minecraft:stone"), Some(stone));
        assert_eq!(table.look("mod:lamp").unwrap().unevenness, 100);

        let wrong = "10203 0 dirt\n102030 101 dirt\n102030 0\n102030 0 dirt !\n102030 0 Dirt\n";
        let (table, faults) =
            Measured::read(&format!("{TABLE}{wrong}000000 1 stone\n000000 1 sand")).unwrap();
        let lines = (8..13).map(TableFault::Line);
        let twice = TableFault::Twice(13, "minecraft:stone".into());
        let count = TableFault::Count { told: 2, found: 9 };
        assert_eq!(faults, lines.chain([twice, count]).collect::<Vec<_>>());
        assert_eq!(table.look("minecraft:stone"), Some(stone));
        assert!(table.look("minecraft:sand").is_some() && table.look("minecraft:dirt").is_none());
    }

    #[test]
    fn other_files_are_no_tables() {
        for text in [
            "",
            "102030 0 stone",
            "souledit-block-colors 2\nversion 7 1.2.3\nblocks 0",
            "souledit-block-colors 1\nblocks 0",
            "souledit-block-colors 1\nversion x 1.2.3\nblocks 0",
        ] {
            assert_eq!(
                Measured::read(text).unwrap_err(),
                TableFault::NoTable,
                "{text}"
            );
        }
    }

    #[test]
    fn damaged_tables_are_read_without_a_crash() {
        for seed in 0..2000 {
            let random = PositionRandom::new(seed);
            let mut bytes = TABLE.as_bytes().to_vec();
            for place in 0..4 {
                let number = random.at(crate::common::pos::BlockPos::new(place, 0, 0));
                let at = usize::try_from(number % bytes.len() as u64).unwrap();
                bytes[at] = number.to_le_bytes()[7];
            }
            // It must end, whatever the answer.
            let _ = Measured::read(&String::from_utf8_lossy(&bytes));
        }
    }
}
