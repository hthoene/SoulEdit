//! Blocks from before Minecraft 1.13, whose numbers the server upgrades as a chunk.
//!
//! Many numbers mean nothing alone: the colour of a bed or a banner, what a skull or a flower pot
//! is, stands in the data of the block, and half of a door in the other half. The server knows all
//! that for chunks. It gets nothing that does not matter for the blocks, so the time and the memory
//! an upgrade takes stay small, whatever else a chunk has.
//!
//! The server leaves to a loaded world what a chunk cannot know: how blocks join those beside
//! them. The updates of the game do most of that later. Two things they do not bring back, so they
//! are worked out here, also across the borders of a stack: how far leaves are from a log, since
//! those far away decay, and which chests are double.

use std::collections::HashSet;
use std::ops::RangeInclusive;
use std::sync::Arc;

use super::{Job, Origin, Refused};
use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::harmless;
use crate::common::nbt::{Compound, Tag, write_named};
use crate::common::pos::{BlockIndex, BlockPos, SECTION_BLOCKS, SectionPos};
use crate::common::section::Section;
use crate::common::state::{DataVersion, StateTable};
use crate::snapshot::upgraded_blocks;

const LEAVES: [u16; 2] = [18, 161];
const LOGS: [u16; 2] = [17, 162];
const CHESTS: [u16; 2] = [54, 146];
const NOTE_BLOCK: u16 = 25;
const FLOWER_POT: u16 = 140;
/// What a flower pot held by its data value before 1.7, when it had no data besides.
const IN_POTS: [(&str, i32); 14] = [
    ("", 0),
    ("red_flower", 0),
    ("yellow_flower", 0),
    ("sapling", 0),
    ("sapling", 1),
    ("sapling", 2),
    ("sapling", 3),
    ("red_mushroom", 0),
    ("brown_mushroom", 0),
    ("cactus", 0),
    ("deadbush", 0),
    ("tallgrass", 2),
    ("sapling", 4),
    ("sapling", 5),
];
/// The numbers that these items had in 1.7.
const PLANTS: [(i64, &str); 8] = [
    (6, "sapling"),
    (31, "tallgrass"),
    (32, "deadbush"),
    (37, "yellow_flower"),
    (38, "red_flower"),
    (39, "brown_mushroom"),
    (40, "red_mushroom"),
    (81, "cactus"),
];
/// Kinds up to 255 that no version had.
const MISSING: [u16; 2] = [253, 254];
/// Kinds that join those beside them: stairs, fences and their gates, panes and bars, walls,
/// redstone, tripwire, vines, stems and chorus plants.
const JOINING: [u16; 37] = [
    53, 55, 67, 85, 101, 102, 104, 105, 106, 107, 108, 109, 113, 114, 128, 132, 134, 135, 136, 139,
    156, 160, 163, 164, 180, 183, 184, 185, 186, 187, 188, 189, 190, 191, 192, 199, 203,
];

/// Leaves farther away from a log decay.
const FARTHEST_LEAVES: u8 = 7;
/// So many blocks around a stack count for the leaves in it.
const MARGIN: usize = 6;
/// A stack with them.
const WIDTH: usize = 16 + 2 * MARGIN;
/// Longer texts are no name of an item in a flower pot.
const LONGEST_ITEM: usize = 100;

/// The numbers of the blocks of a section, the kind times 16 and the data value.
pub(crate) type Numbers = Box<[u16; SECTION_BLOCKS]>;

/// Up to 16 sections above each other.
#[derive(Debug)]
pub(crate) struct Stack {
    /// The section at its foot, a multiple of 16.
    pub foot: SectionPos,
    /// The sections with blocks, counted from the foot.
    pub sections: Vec<(usize, Numbers)>,
    /// What the server has to know of the data of the blocks.
    pub entities: Vec<Tag>,
    /// The biomes of the columns as they were stored, if they are wanted, and those of this server.
    pub biomes: Option<(Tag, Arc<BiomeTable>)>,
    /// The dimension it was in.
    pub dimension: &'static str,
    /// Whether 1.2 has made it of a chunk in the form before `.mca`, whose doors said less.
    pub is_converted: bool,
    pub around: Option<Around>,
    pub states: Arc<StateTable>,
}

/// The logs, leaves and chests in and around a stack.
#[derive(Debug)]
pub(crate) struct Around {
    /// The section it begins with, counted from the foot.
    low: usize,
    numbers: Vec<u16>,
}

/// What a stack has become.
#[derive(Debug)]
pub(crate) struct Named {
    pub foot: SectionPos,
    pub sections: Vec<(usize, Section)>,
    /// Those of the sections with and without blocks.
    pub biomes: Vec<(usize, Section<BiomeId>)>,
    pub unknown: Vec<String>,
}

/// The kind of a block with this number.
pub(crate) const fn kind(number: u16) -> u16 {
    number >> 4
}

/// Whether blocks of a kind join those beside them.
pub(crate) fn is_joining(kind: u16) -> bool {
    JOINING.contains(&kind)
}

/// Whether a kind matters for the leaves and chests around it.
pub(crate) fn counts_around(kind: u16) -> bool {
    [LEAVES, LOGS, CHESTS].as_flattened().contains(&kind)
}

/// What the data of a block says of the block itself.
pub(crate) struct Telling(&'static str, &'static [&'static str]);

impl Telling {
    /// That of a kind; `None` if its number says everything.
    pub const fn of(kind: u16) -> Option<Self> {
        Some(match kind {
            NOTE_BLOCK => Self("minecraft:noteblock", &["note", "powered"]),
            26 => Self("minecraft:bed", &["color"]),
            FLOWER_POT => Self("minecraft:flower_pot", &["Item", "Data"]),
            144 => Self("minecraft:skull", &["SkullType", "Rot"]),
            176 | 177 => Self("minecraft:banner", &["Base"]),
            _ => return None,
        })
    }

    /// The part of the data that says it, for a block of a stack.
    pub fn part(&self, at: BlockPos, data: &Compound) -> Tag {
        let kept = self.1.iter().filter_map(|&name| {
            let value = data.get(name)?;
            let is_small = match value {
                Tag::Byte(_) | Tag::Short(_) | Tag::Int(_) => true,
                Tag::String(text) => text.len() <= LONGEST_ITEM,
                _ => false,
            };
            is_small.then(|| (Box::from(name), value.clone()))
        });
        let mut part: Compound = kept.collect();
        let item = part.get("Item").and_then(whole);
        if let Some(item) = item {
            let plant = PLANTS.iter().find(|(number, _)| *number == item);
            let plant = plant.map_or(String::new(), |(_, name)| format!("minecraft:{name}"));
            part.insert("Item", Tag::String(plant));
        }
        self.at(at, part)
    }

    fn at(&self, at: BlockPos, mut part: Compound) -> Tag {
        part.insert("id", Tag::String(self.0.to_owned()));
        let place = [at.x & 15, at.y & 255, at.z & 15];
        for (name, at) in ["x", "y", "z"].into_iter().zip(place) {
            part.insert(name, Tag::Int(at));
        }
        Tag::Compound(part)
    }
}

fn whole(tag: &Tag) -> Option<i64> {
    match *tag {
        Tag::Byte(number) => Some(number.into()),
        Tag::Short(number) => Some(number.into()),
        Tag::Int(number) => Some(number.into()),
        _ => None,
    }
}

/// Tells of the flower pots in these sections that have no data what their data value says they
/// hold. The server does not know that.
pub(crate) fn fill_pots(sections: &[(usize, Numbers)], entities: &mut Vec<Tag>) {
    let is_pot = |number: &u16| kind(*number) == FLOWER_POT;
    let mut told = None;
    for (up, numbers) in sections {
        if !numbers.iter().any(is_pot) {
            continue;
        }
        let told = told.get_or_insert_with(|| {
            let places = entities.iter().filter_map(|entity| match entity {
                Tag::Compound(entity) => {
                    Some(["x", "y", "z"].map(|axis| entity.get(axis).and_then(whole)))
                }
                _ => None,
            });
            places.collect::<HashSet<_>>()
        });
        let pots = BlockIndex::all()
            .zip(&**numbers)
            .filter(|(_, number)| is_pot(number));
        for (block, &number) in pots {
            let at = block.get();
            let place = [at & 15, up * 16 + (at >> 8), at >> 4 & 15];
            let [x, y, z] = place.map(|at| i32::try_from(at).unwrap_or(0));
            if told.contains(&[x, y, z].map(|at| Some(at.into()))) {
                continue;
            }
            let (item, data) = IN_POTS.get(usize::from(number & 15)).unwrap_or(&IN_POTS[0]);
            let item = if item.is_empty() {
                String::new()
            } else {
                format!("minecraft:{item}")
            };
            let part = compound([("Item", Tag::String(item)), ("Data", Tag::Int(*data))]);
            entities
                .extend(Telling::of(FLOWER_POT).map(|pot| pot.at(BlockPos::new(x, y, z), part)));
        }
    }
}

/// Whether what the data of a kind said is only a part of the block now.
pub(crate) fn has_no_data_now(kind: u16) -> bool {
    [NOTE_BLOCK, FLOWER_POT].contains(&kind)
}

/// Whether a kind from 0 to 4095 is one that no version had.
pub(crate) fn is_missing(kind: u16) -> bool {
    kind > 255 || MISSING.contains(&kind)
}

/// Whether what a kind is depends on the logs, leaves and chests around it.
pub(crate) fn looks_around(kind: u16) -> bool {
    LEAVES.contains(&kind) || CHESTS.contains(&kind)
}

impl Stack {
    /// The stack as the game has stored a chunk before 1.13.
    fn record(&self, version: DataVersion) -> Result<Vec<u8>, Refused> {
        let sections = self.sections.iter().map(|(up, numbers)| {
            let kinds = numbers.iter().map(|&n| kind(n).to_le_bytes()[0]);
            let kinds = kinds.map(u8::cast_signed).collect();
            let halves = numbers.as_chunks::<2>().0.iter();
            let data = halves.map(|[low, high]| ((low & 15) | (high & 15) << 4).to_le_bytes()[0]);
            let data = data.map(u8::cast_signed).collect();
            let up = Tag::Byte(i8::try_from(*up).unwrap_or(0));
            let section = [
                ("Y", up),
                ("Blocks", Tag::ByteArray(kinds)),
                ("Data", Tag::ByteArray(data)),
            ];
            Tag::Compound(compound(section))
        });
        let mut level = compound([
            ("xPos", Tag::Int(0)),
            ("zPos", Tag::Int(0)),
            ("TerrainPopulated", Tag::Byte(1)),
            ("LightPopulated", Tag::Byte(1)),
            ("Sections", Tag::List(sections.collect())),
            ("TileEntities", Tag::List(self.entities.clone())),
            ("Entities", Tag::List(Vec::new())),
        ]);
        if let Some((biomes, _)) = &self.biomes {
            level.insert("Biomes", biomes.clone());
        }
        if self.is_converted {
            level.insert("convertedFromAlphaFormat", Tag::Byte(1));
        }
        let chunk = compound([
            ("DataVersion", Tag::Int(version.0)),
            ("Level", Tag::Compound(level)),
        ]);
        let mut bytes = Vec::new();
        write_named("", &chunk, &mut bytes).map_err(|error| Refused::Other(error.to_string()))?;
        Ok(bytes)
    }

    /// Upgrades it, which takes the server some milliseconds.
    pub fn upgrade(&self, origin: &Origin) -> Result<Named, Refused> {
        let upgraded = origin.chunk(self.dimension, &self.record(origin.version())?)?;
        let read = upgraded_blocks(
            &upgraded,
            &self.states,
            self.biomes.as_ref().map(|(_, table)| &**table),
        );
        let unread = || Refused::Other("the answer cannot be read".to_owned());
        let (mut all, unknown) = read.map_err(|_| unread())?;
        let biomes = all.iter_mut().filter_map(|section| {
            let up = usize::try_from(section.y).ok().filter(|up| *up < 16)?;
            Some((up, section.biomes.take()?))
        });
        let biomes = biomes.collect();
        let distances = self.around.as_ref().map(Around::distances);
        let mut sections = Vec::with_capacity(self.sections.len());
        for (up, numbers) in &self.sections {
            let own = all
                .iter()
                .position(|section| usize::try_from(section.y) == Ok(*up));
            let mut blocks = all.swap_remove(own.ok_or_else(unread)?).blocks;
            if let (Some(around), Some(distances)) = (&self.around, &distances) {
                self.join(*up, numbers, &mut blocks, (around, distances));
            }
            sections.push((*up, blocks));
        }
        Ok(Named {
            foot: self.foot,
            sections,
            biomes,
            unknown: unknown.iter().map(|name| harmless(name)).collect(),
        })
    }

    /// Gives leaves their distance and chests their other half.
    fn join(
        &self,
        up: usize,
        numbers: &Numbers,
        blocks: &mut Section,
        (around, distances): (&Around, &[u8]),
    ) {
        const DISTANCES: [&str; 7] = ["1", "2", "3", "4", "5", "6", "7"];
        for (block, &number) in BlockIndex::all().zip(&**numbers) {
            let kind = kind(number);
            let place = around.place(up, block);
            let (property, value) = if LEAVES.contains(&kind) {
                let distance = usize::from(distances[place]).clamp(1, DISTANCES.len());
                ("distance", DISTANCES[distance - 1])
            } else if CHESTS.contains(&kind)
                && let Some(half) = around.half(place, number)
            {
                ("type", half)
            } else {
                continue;
            };
            let state = blocks.get(block);
            let known = self.states.block_of(state);
            let new = known.and_then(|known| known.with(state, known.property(property)?, value));
            if let Some(new) = new {
                blocks.set(block, new);
            }
        }
    }
}

impl Job for Stack {
    type Done = Result<Named, Refused>;
    /// Each takes up to 0.7 MiB, most of it for [`Around`].
    const ON_THE_WAY: usize = 8;
    const AT_ONCE: usize = 1;

    fn bytes(&self, most: usize) -> usize {
        // A chunk cannot be left out. With little memory each has it alone.
        let entities = self.entities.len() * 128;
        (self.sections.len() * (SECTION_BLOCKS + SECTION_BLOCKS / 2) + entities).min(most)
    }

    fn run(&self, origin: &Origin, _: usize) -> Self::Done {
        self.upgrade(origin)
    }

    fn lost(&self) -> Self::Done {
        let why = "the work on it has ended".to_owned();
        Err(Refused::Other(why))
    }
}

impl Around {
    /// Of a stack with these sections, without what is beside it.
    pub fn new(sections: &[(usize, Numbers)]) -> Self {
        let first = sections.first().map_or(0, |(up, _)| *up);
        let last = sections.last().map_or(0, |(up, _)| *up);
        let (low, high) = (first.saturating_sub(1), (last + 1).min(15));
        let mut around = Self {
            low,
            numbers: vec![0; WIDTH * WIDTH * 16 * (high - low + 1)],
        };
        for (up, own) in sections {
            around.put([0, 0], *up, own);
        }
        around
    }

    /// The sections that count, counted from the foot of the stack.
    pub const fn heights(&self) -> RangeInclusive<usize> {
        self.low..=self.low + self.numbers.len() / (WIDTH * WIDTH * 16) - 1
    }

    /// The directions to the stacks beside it.
    pub fn sides() -> impl Iterator<Item = [i32; 2]> {
        let all = (-1..=1).flat_map(|x| (-1..=1).map(move |z| [x, z]));
        all.filter(|side| *side != [0, 0])
    }

    /// Where a block of the stack is.
    const fn place(&self, up: usize, block: BlockIndex) -> usize {
        let at = block.get();
        let (x, z, y) = (at & 15, at >> 4 & 15, at >> 8);
        let y = (up - self.low) * 16 + y;
        (y * WIDTH + z + MARGIN) * WIDTH + x + MARGIN
    }

    /// Takes what counts of a section of the stack, or of one beside it in the direction `[x, z]`.
    pub fn put(&mut self, beside: [i32; 2], up: usize, numbers: &Numbers) {
        // Which blocks of the section count, and where the first one goes.
        let [(xs, to_x), (zs, to_z)] = beside.map(|step| match step {
            -1 => (16 - MARGIN..16, 0),
            0 => (0..16, MARGIN),
            _ => (0..MARGIN, MARGIN + 16),
        });
        for y in 0..16 {
            for z in zs.clone() {
                let from = (y * 16 + z) * 16;
                let row = (((up - self.low) * 16 + y) * WIDTH + z - zs.start + to_z) * WIDTH + to_x;
                let into = &mut self.numbers[row..row + xs.len()];
                let own = &numbers[from + xs.start..from + xs.end];
                for (into, &number) in into.iter_mut().zip(own) {
                    if counts_around(kind(number)) {
                        *into = number;
                    }
                }
            }
        }
    }

    /// The places beside one, as far as there are any.
    fn beside(&self, place: usize) -> impl Iterator<Item = usize> {
        let layer = WIDTH * WIDTH;
        let axes = [
            (1, place % WIDTH, WIDTH),
            (WIDTH, place / WIDTH % WIDTH, WIDTH),
            (layer, place / layer, self.numbers.len() / layer),
        ];
        axes.into_iter().flat_map(move |(step, at, count)| {
            let back = (at > 0).then(|| place - step);
            back.into_iter()
                .chain((at + 1 < count).then_some(place + step))
        })
    }

    /// How far each of the leaves is from a log, going through leaves.
    fn distances(&self) -> Vec<u8> {
        let mut distances = vec![FARTHEST_LEAVES; self.numbers.len()];
        let is = |place: usize, kinds: [u16; 2]| kinds.contains(&kind(self.numbers[place]));
        let mut last: Vec<_> = (0..distances.len()).filter(|&at| is(at, LOGS)).collect();
        for distance in 1..FARTHEST_LEAVES {
            let mut next = Vec::new();
            for place in last.into_iter().flat_map(|place| self.beside(place)) {
                if distances[place] == FARTHEST_LEAVES && is(place, LEAVES) {
                    distances[place] = distance;
                    next.push(place);
                }
            }
            last = next;
        }
        distances
    }

    /// Which half of a double chest one is; `None` for a single one.
    fn half(&self, place: usize, number: u16) -> Option<&'static str> {
        // The other half of a left one lies clockwise from the side it opens to.
        let (clockwise, other) = match number & 15 {
            3 => (place - 1, place + 1),
            4 => (place - WIDTH, place + WIDTH),
            5 => (place + WIDTH, place - WIDTH),
            _ => (place + 1, place - 1),
        };
        let is_other = |at: usize| self.numbers[at] == number;
        match (is_other(clockwise), is_other(other)) {
            (true, false) => Some("left"),
            (false, true) => Some("right"),
            _ => None,
        }
    }
}

fn compound<const N: usize>(entries: [(&str, Tag); N]) -> Compound {
    let entries = entries.into_iter();
    entries
        .map(|(name, value)| (Box::from(name), value))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::Rng;

    fn random(seed: u64, kinds: &[u16]) -> Around {
        let mut rng = Rng::new(seed);
        let count = u32::try_from(kinds.len()).unwrap();
        let numbers = (0..WIDTH * WIDTH * 16).map(|_| kinds[rng.below(count) as usize] << 4);
        Around {
            low: 0,
            numbers: numbers.collect(),
        }
    }

    #[test]
    fn flower_pots_hold_what_their_data_value_or_the_number_of_an_item_says() {
        let pot = Telling::of(FLOWER_POT).unwrap();
        let told = |tag: &Tag| match tag {
            Tag::Compound(data) => (data.get("Item").cloned(), data.get("Data").cloned()),
            _ => (None, None),
        };
        let holds = |item: &str, data| {
            let item = Tag::String(item.to_owned());
            (Some(item), Some(Tag::Int(data)))
        };
        let data = compound([("Item", Tag::Int(38)), ("Data", Tag::Int(4))]);
        let mut entities = vec![pot.part(BlockPos::new(1, 17, 0), &data)];
        let mut numbers: Numbers = Box::new([0; SECTION_BLOCKS]);
        for (at, value) in [(0, 0), (256, 13), (257, 1)] {
            numbers[at] = FLOWER_POT << 4 | value;
        }
        fill_pots(&[(1, numbers)], &mut entities);
        let all: Vec<_> = entities.iter().map(told).collect();
        let tulip = holds("minecraft:red_flower", 4);
        assert_eq!(all, [tulip, holds("", 0), holds("minecraft:sapling", 5)]);
        let Tag::Compound(last) = &entities[2] else {
            panic!("{entities:?}")
        };
        let place = ["x", "y", "z"].map(|axis| last.get(axis).and_then(whole));
        assert_eq!(place, [Some(0), Some(17), Some(0)]);
    }

    #[test]
    fn leaves_know_the_shortest_way_to_a_log() {
        for (seed, kinds) in [
            (1, &[0, 0, 0, 18][..]),
            (2, &[18, 18, 161, 0]),
            (3, &[18; 9]),
        ] {
            let mut around = random(seed, kinds);
            let mut rng = Rng::new(seed);
            for _ in 0..12 {
                let at = rng.below(u32::try_from(around.numbers.len()).unwrap());
                around.numbers[at as usize] = 17 << 4;
            }
            // The slow way: each looks at those beside it until nothing changes.
            let is = |at: usize, kinds: [u16; 2]| kinds.contains(&kind(around.numbers[at]));
            let count = around.numbers.len();
            let mut slow: Vec<u8> = (0..count)
                .map(|at| if is(at, LOGS) { 0 } else { 7 })
                .collect();
            for _ in 0..7 {
                for at in (0..count).filter(|&at| is(at, LEAVES)) {
                    let y = at / (WIDTH * WIDTH);
                    let (x, z) = (at % WIDTH, at / WIDTH % WIDTH);
                    for other in [
                        (x > 0).then(|| at - 1),
                        (x < WIDTH - 1).then(|| at + 1),
                        (z > 0).then(|| at - WIDTH),
                        (z < WIDTH - 1).then(|| at + WIDTH),
                        (y > 0).then(|| at - WIDTH * WIDTH),
                        (y < 15).then(|| at + WIDTH * WIDTH),
                    ] {
                        let Some(other) = other else { continue };
                        slow[at] = slow[at].min(slow[other] + 1);
                    }
                }
            }
            let fast = around.distances();
            for at in (0..count).filter(|&at| is(at, LEAVES)) {
                assert_eq!(fast[at], slow[at], "{seed}: {at}");
            }
        }
    }
}
