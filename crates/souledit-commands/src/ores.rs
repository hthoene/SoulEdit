//! The ores of `//ores`, as the configuration names them.

use std::collections::BTreeMap;

use souledit_core::op::{MAX_ATTEMPTS, MAX_ORE_SIZE};
use soulkit::config::{
    Decimal, Entry, Mark, Marks, Part, Reader, Rule, Section, Table, Text, Value, Whole,
};
use soulkit::message::Message;

/// The heights that can be given.
pub const HEIGHTS: (i32, i32) = (-10_000, 10_000);

/// The most entries.
const MOST: usize = 200;

/// One kind of vein: the arguments of an `//ore`.
#[derive(Clone, Debug, PartialEq)]
pub struct Ore {
    /// The blocks it can replace.
    pub mask: String,
    /// What it consists of.
    pub pattern: String,
    /// The blocks of a vein.
    pub size: u32,
    /// How often one may start in a chunk.
    pub frequency: u32,
    /// In how many of 100 cases it does.
    pub rarity: f64,
    /// The lowest height.
    pub min_y: i32,
    /// The highest height.
    pub max_y: i32,
}

/// The table of ores by names an admin chooses.
#[derive(Clone, Debug, PartialEq)]
pub struct OreTable(pub BTreeMap<String, Ore>);

/// Name, what it is, block, size, frequency, lowest and highest height. Chosen so that a mountain
/// or a cave of stone looks as if it had been there from the start.
type Usual = (&'static str, &'static str, &'static str, u32, u32, i32, i32);

const USUAL: &[Usual] = &[
    ("coal", "Coal in stone.", "coal_ore", 16, 20, 0, 192),
    ("copper", "Copper in stone.", "copper_ore", 10, 15, -16, 112),
    (
        "diamond",
        "Diamonds in stone.",
        "diamond_ore",
        6,
        6,
        -64,
        16,
    ),
    ("emerald", "Emeralds in stone.", "emerald_ore", 2, 5, 0, 256),
    ("gold", "Gold in stone.", "gold_ore", 8, 5, -64, 32),
    ("iron", "Iron in stone.", "iron_ore", 8, 14, -64, 72),
    (
        "lapis",
        "Lapis lazuli in stone.",
        "lapis_ore",
        6,
        4,
        -64,
        64,
    ),
    (
        "redstone",
        "Redstone in stone.",
        "redstone_ore",
        7,
        10,
        -64,
        16,
    ),
];

/// The same in deepslate, which has blocks of its own.
const DEEP: [&str; 8] = [
    "Coal in deepslate.",
    "Copper in deepslate.",
    "Diamonds in deepslate.",
    "Emeralds in deepslate.",
    "Gold in deepslate.",
    "Iron in deepslate.",
    "Lapis lazuli in deepslate.",
    "Redstone in deepslate.",
];

/// All entries of the default file with what they are.
fn usual() -> impl Iterator<Item = (String, &'static str, Ore)> {
    USUAL.iter().zip(DEEP).flat_map(|(&usual, deep)| {
        let (name, about, block, size, frequency, min_y, max_y) = usual;
        let ore = |mask: &str, pattern: String| Ore {
            mask: mask.to_owned(),
            pattern,
            size,
            frequency,
            rarity: 100.0,
            min_y,
            max_y,
        };
        [
            (
                name.to_owned(),
                about,
                ore("##stone_ore_replaceables", block.to_owned()),
            ),
            (
                format!("deepslate-{name}"),
                deep,
                ore("##deepslate_ore_replaceables", format!("deepslate_{block}")),
            ),
        ]
    })
}

impl Default for OreTable {
    fn default() -> Self {
        Self(usual().map(|(name, _, ore)| (name, ore)).collect())
    }
}

/// An ore as a list: `["stone", "coal_ore", 16, 20, 100, 0, 192]`.
#[derive(Clone, Copy, Debug)]
struct OneOre;

const SIZE: Whole<u32> = Whole(1, MAX_ORE_SIZE);
const FREQUENCY: Whole<u32> = Whole(0, MAX_ATTEMPTS);
const RARITY: Decimal = Decimal(0.0, 100.0);
const HEIGHT: Whole<i32> = Whole(HEIGHTS.0, HEIGHTS.1);

impl Rule for OneOre {
    type Value = Ore;

    fn read(&self, value: &Value<'_>) -> Result<Ore, Message> {
        let values: Vec<_> = value.as_list().into_iter().flatten().collect();
        let [mask, pattern, size, frequency, rarity, min_y, max_y] = &values[..] else {
            return Err(Message::new("common.config.not-ore"));
        };
        Ok(Ore {
            mask: Text.read(mask)?,
            pattern: Text.read(pattern)?,
            size: SIZE.read(size)?,
            frequency: FREQUENCY.read(frequency)?,
            rarity: RARITY.read(rarity)?,
            min_y: HEIGHT.read(min_y)?,
            max_y: HEIGHT.read(max_y)?,
        })
    }

    fn write(&self, ore: &Ore) -> String {
        let (mask, pattern) = (Text.write(&ore.mask), Text.write(&ore.pattern));
        format!(
            "[{mask}, {pattern}, {}, {}, {}, {}, {}]",
            ore.size, ore.frequency, ore.rarity, ore.min_y, ore.max_y
        )
    }
}

impl Section for OreTable {
    const ABOUT: &'static str = "\
The veins of //ores, each with a name of your choice and the arguments of //ore: which blocks
they replace, what they consist of, blocks per vein, how many may start in a chunk, in how many
percent of the cases they do, lowest and highest height. If this section is there, only the
veins it names count.
";

    fn read(&mut self, reader: &mut Reader<'_>, path: &str) {
        reader.read(path, &mut self.0, &Table(OneOre, MOST));
    }

    fn parts(&self, path: &str) -> Vec<Part> {
        let entries = self.0.iter().map(|(name, ore)| {
            let known = usual().find(|(usual, ..)| usual == name);
            let about = known.map_or("Veins of your own.", |(_, about, _)| about);
            Entry::new(name, about, OneOre.write(ore)).with_marks(Marks::of(Mark::Normal))
        });
        vec![Part::new(path, Self::ABOUT, entries.collect()).only_together()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_in_the_file_replaces_the_usual_ores() {
        let read = |text: &str| {
            let mut reader = Reader::new("", text);
            let mut table = OreTable::default();
            table.read(&mut reader, "ores");
            let problems: Vec<_> = reader.finish().into_iter().map(|p| p.key).collect();
            (table.0, problems)
        };
        assert_eq!(read("").0.len(), 16);
        let (table, problems) = read("[ores]\nclay = ['dirt', 'clay', 5, 3, 0.5, 9, -9]");
        assert_eq!((table.len(), &problems[..]), (1, &[][..]));
        assert_eq!((table["clay"].rarity, table["clay"].max_y), (0.5, -9));
        for wrong in [
            "['dirt', 'clay', 5]",
            "5",
            "['dirt', 'clay', 0, 3, 5, 9, 9]",
        ] {
            let (table, problems) = read(&format!("[ores]\nclay = {wrong}"));
            assert_eq!(
                (table.len(), &problems[..]),
                (0, &["ores.clay".to_owned()][..])
            );
        }
        assert_eq!(read("[ores]").0.len(), 0);
    }
}
