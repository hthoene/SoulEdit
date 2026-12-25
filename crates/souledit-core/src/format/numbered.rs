//! Finds out what the numbers of blocks from before Minecraft 1.13 are now.
//!
//! Many of them mean nothing alone: the colour of a bed or a banner, what a skull or a flower pot
//! is, stands in the data of the block, and half of a door in the other half. The server knows
//! all that for chunks. So the box is cut into stacks of 16 × 16 blocks, up to 256 high, and each
//! goes to the server as a chunk of the overworld, on several workers.
//!
//! The server leaves to a loaded world what a chunk cannot know: how blocks join those beside
//! them. The updates of the game do most of that later. Two things they do not bring back, so they
//! are worked out here, also across the borders of the stacks: how far leaves are from a log, since
//! those far away decay, and which chests are double.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use super::FormatError;
use super::filling::{Filling, NOTHING};
use super::parts::Parts;
use crate::common::harmless;
use crate::common::nbt::{Compound, EncodedCompound, Tag, write_named};
use crate::common::pos::{BlockIndex, SECTION_BLOCKS, SectionPos};
use crate::common::section::Section;
use crate::common::state::{DataVersion, StateId, StateTable};
use crate::entity::LIMITS;
use crate::snapshot::upgraded_blocks;
use crate::upgrade::{Job, Origin, Queue};

/// The data of blocks and entities had other types up to 1.10. This is 1.9, which wrote data like
/// 1.8 and 1.10.
const ANCIENT: DataVersion = DataVersion(169);

const LEAVES: [u16; 2] = [18, 161];
const LOGS: [u16; 2] = [17, 162];
const CHESTS: [u16; 2] = [54, 146];
const NOTE_BLOCK: u16 = 25;
const FLOWER_POT: u16 = 140;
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
/// As many stacks as are looked at to find one with blocks.
const LOOKED_AT: usize = 64;
/// Longer texts are no name of an item in a flower pot.
const LONGEST_ITEM: usize = 100;

/// The numbers of the blocks of a section, the kind times 16 and the data value.
type Numbers = Box<[u16; SECTION_BLOCKS]>;

/// What a file with numbers has besides the kinds of its blocks.
#[derive(Debug)]
pub struct Numbered {
    data: Filling,
    /// The bits of the kinds above 255.
    high: Option<Filling>,
}

/// The blocks of a file on their way from numbers to states.
#[derive(Debug)]
pub struct Naming {
    queue: Queue<Stack>,
    stacks: Stacks,
}

/// What the stacks are made of and go back to.
#[derive(Debug)]
struct Stacks {
    /// Takes the states.
    parts: Parts,
    kinds: Filling,
    numbered: Numbered,
    /// The number of the next stack: first those above each other, then along z, then x.
    next: usize,
    count: usize,
    done: usize,
    /// The first block entity of the next stack.
    entity: usize,
    /// The numbers that the states have in the clipboard.
    known: HashMap<StateId, u16>,
    air: u16,
    /// Kinds and names that nobody knows here.
    unknown_kinds: BTreeSet<u16>,
    unknown_names: BTreeSet<String>,
    buffers: [Section<u16>; 3],
}

/// Up to 16 sections above each other.
#[derive(Debug)]
struct Stack {
    /// The section at its foot, a multiple of 16.
    foot: SectionPos,
    /// The sections with blocks, counted from the foot.
    sections: Vec<(usize, Numbers)>,
    /// What the server has to know of the data of the blocks.
    entities: Vec<Tag>,
    around: Option<Around>,
    states: Arc<StateTable>,
}

/// The logs, leaves and chests in and around a stack.
#[derive(Debug)]
struct Around {
    /// The section it begins with, counted from the foot.
    low: usize,
    numbers: Vec<u16>,
}

/// What a stack has become.
#[derive(Debug)]
struct Named {
    foot: SectionPos,
    sections: Vec<(usize, Section)>,
    unknown: Vec<String>,
}

impl Numbered {
    /// Nothing yet for the blocks of `kinds`.
    pub fn new(kinds: &Filling) -> Result<Self, FormatError> {
        Ok(Self {
            data: kinds.another()?,
            high: None,
        })
    }

    /// The data values.
    pub const fn data(&mut self) -> &mut Filling {
        &mut self.data
    }

    /// The higher bits of the kinds.
    pub fn high(&mut self) -> Result<&mut Filling, FormatError> {
        if self.high.is_none() {
            self.high = Some(self.data.another()?);
        }
        self.high.as_mut().ok_or(FormatError::Damaged)
    }

    /// Whether every block has all that a file tells of it.
    pub fn is_whole(&self) -> bool {
        self.data.is_whole() && self.high.as_ref().is_none_or(Filling::is_whole)
    }
}

/// The version of data that a file with numbers has, if its type tells that it is older than the
/// blocks: up to 1.10 types were names like `EnderChest`.
pub fn version_of(data: &Compound) -> Option<DataVersion> {
    match data.get("id") {
        Some(Tag::String(id)) if id.starts_with(|c: char| c.is_ascii_uppercase()) => Some(ANCIENT),
        _ => None,
    }
}

const fn kind(number: u16) -> u16 {
    number >> 4
}

fn is_joining(kind: u16) -> bool {
    JOINING.contains(&kind)
}

fn counts_around(kind: u16) -> bool {
    [LEAVES, LOGS, CHESTS].as_flattened().contains(&kind)
}

impl Naming {
    /// Begins with a file whose blocks are numbers; gives any other back.
    pub fn new(mut parts: Parts) -> Result<Result<Self, Box<Parts>>, FormatError> {
        let Some(numbered) = parts.numbered.take() else {
            return Ok(Err(Box::new(parts)));
        };
        let (origin, upgraders) = parts.upgrade().ok_or(FormatError::NotUpgraded)?;
        let new = parts.blocks.another()?;
        let kinds = std::mem::replace(&mut parts.blocks, new);
        let stacks = Stacks::new(parts, kinds, numbered)?;
        Ok(Ok(Self {
            queue: Queue::new(origin, upgraders),
            stacks,
        }))
    }

    /// How many stacks are done, and how much there is to upgrade with the data that follows.
    pub fn progress(&self) -> [usize; 2] {
        let Stacks {
            parts, done, count, ..
        } = &self.stacks;
        [*done, count + parts.records()]
    }

    /// Goes on with a stack or a few; `true` once all are done.
    pub fn step(&mut self) -> Result<bool, FormatError> {
        let (stacks, mut failed) = (&mut self.stacks, None);
        let done = self.queue.step(|| {
            let next = stacks.next();
            next.unwrap_or_else(|error| {
                failed = Some(error);
                None
            })
        });
        if let Some(error) = failed {
            return Err(error);
        }
        for named in done {
            stacks.take(named?)?;
        }
        Ok(stacks.done == stacks.count)
    }

    /// The file as if its blocks had always had names.
    pub fn finish(self) -> Parts {
        let Stacks {
            mut parts,
            count,
            unknown_kinds,
            unknown_names,
            ..
        } = self.stacks;
        for kind in unknown_kinds {
            parts.strange.tell(&kind.to_string());
        }
        for name in unknown_names {
            parts.strange.tell(&name);
        }
        parts.have_names(count);
        parts
    }
}

impl Stacks {
    fn new(mut parts: Parts, kinds: Filling, numbered: Numbered) -> Result<Self, FormatError> {
        let grid = kinds.grid();
        let along = |low: i32, high: i32| high.abs_diff(low) as usize + 1;
        // As many as the sections at most, which are counted.
        let count = along(grid.low.x, grid.high.x)
            * along(grid.low.z, grid.high.z)
            * along(grid.low.y >> 4, grid.high.y >> 4);
        // Of two for the same block the later one stays behind the other.
        parts.block_entities.sort_by_key(|(at, _)| {
            let section = at.section();
            (section.x, section.z, section.y >> 4)
        });
        let state = parts.states().parse("air").ok();
        let air = parts.number_state(state.unwrap_or(StateId::KEEP))?;
        Ok(Self {
            parts,
            kinds,
            numbered,
            next: 0,
            count,
            done: 0,
            entity: 0,
            known: state.map(|state| (state, air)).into_iter().collect(),
            air,
            unknown_kinds: BTreeSet::new(),
            unknown_names: BTreeSet::new(),
            buffers: std::array::from_fn(|_| Section::uniform(0)),
        })
    }

    /// The next stack with blocks. `None` if there is none among the next few.
    fn next(&mut self) -> Result<Option<Stack>, FormatError> {
        for _ in 0..LOOKED_AT {
            if self.next >= self.count {
                return Ok(None);
            }
            let foot = self.foot(self.next);
            let grid = self.kinds.grid();
            if foot.z == grid.low.z && foot.y == grid.low.y & !15 {
                // The row before the last one is around no stack any more.
                self.forget_row(foot.x - 2);
            }
            self.next += 1;
            let stack = self.stack(foot)?;
            if stack.sections.is_empty() {
                self.done += 1;
            } else {
                return Ok(Some(stack));
            }
        }
        Ok(None)
    }

    /// The foot of a stack.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "numbers of stacks lie between the corners of the grid"
    )]
    fn foot(&self, number: usize) -> SectionPos {
        let grid = self.kinds.grid();
        let height = grid.high.y.abs_diff(grid.low.y & !15) as usize / 16 + 1;
        let length = grid.high.z.abs_diff(grid.low.z) as usize + 1;
        let (up, rest) = (number % height, number / height);
        SectionPos::new(
            grid.low.x + (rest / length) as i32,
            (grid.low.y & !15) + 16 * up as i32,
            grid.low.z + (rest % length) as i32,
        )
    }

    fn forget_row(&mut self, x: i32) {
        let grid = self.kinds.grid();
        for y in grid.low.y..=grid.high.y {
            for z in grid.low.z..=grid.high.z {
                let Some(number) = grid.number(SectionPos::new(x, y, z)) else {
                    return;
                };
                self.kinds.forget(number);
                self.numbered.data.forget(number);
                if let Some(high) = &mut self.numbered.high {
                    high.forget(number);
                }
            }
        }
    }

    /// The numbers of a section; `None` if it is outside or has nothing but air.
    fn numbers(&mut self, at: SectionPos) -> Result<Option<Numbers>, FormatError> {
        let Some(number) = self.kinds.grid().number(at) else {
            return Ok(None);
        };
        let [kinds, data, high] = &mut self.buffers;
        let has_high = |bits: &&Filling| bits.may_have(number, |bits| bits != 0);
        let bits = self.numbered.high.as_ref().filter(has_high);
        if !self.kinds.copy(number, kinds)? || kinds.as_uniform() == Some(0) && bits.is_none() {
            return Ok(None);
        }
        self.numbered.data.copy(number, data)?;
        match bits {
            Some(bits) => _ = bits.copy(number, high)?,
            None => high.fill(0),
        }
        let mut numbers = Box::new([0; SECTION_BLOCKS]);
        let mut has_blocks = false;
        for (block, into) in BlockIndex::all().zip(&mut *numbers) {
            let kind = kinds.get(block);
            if kind == NOTHING {
                continue;
            }
            let whole = (high.get(block) & 15) << 8 | kind;
            if whole > 255 || MISSING.contains(&whole) {
                self.unknown_kinds.insert(whole);
                continue;
            }
            *into = whole << 4 | data.get(block) & 15;
            has_blocks |= whole != 0;
        }
        Ok(has_blocks.then_some(numbers))
    }

    /// Cuts a stack out. The sections that have only air are done with that.
    fn stack(&mut self, foot: SectionPos) -> Result<Stack, FormatError> {
        let mut sections = Vec::new();
        let mut is_around = false;
        for up in 0..16 {
            let at = foot.offset([0, up, 0]);
            let Some(number) = self.kinds.grid().number(at) else {
                continue;
            };
            let Some(numbers) = self.numbers(at)? else {
                let mut air = Section::uniform(self.air);
                self.parts.blocks.put_section(number, &mut air)?;
                continue;
            };
            let has = |matches: fn(u16) -> bool| {
                let kinds = &self.kinds;
                kinds.may_have(number, matches) && numbers.iter().any(|&n| matches(kind(n)))
            };
            is_around |= has(|kind| LEAVES.contains(&kind) || CHESTS.contains(&kind));
            self.parts.is_unjoined |= !self.parts.is_unjoined && has(is_joining);
            sections.push((up.unsigned_abs() as usize, numbers));
        }
        let around = is_around
            .then(|| self.around(foot, &sections))
            .transpose()?;
        Ok(Stack {
            foot,
            entities: self.entities(foot, &sections)?,
            sections,
            around,
            states: Arc::clone(self.parts.states()),
        })
    }

    /// Looks for the logs, leaves and chests around a stack with these sections.
    fn around(
        &mut self,
        foot: SectionPos,
        sections: &[(usize, Numbers)],
    ) -> Result<Around, FormatError> {
        let first = sections.first().map_or(0, |(up, _)| *up);
        let last = sections.last().map_or(0, |(up, _)| *up);
        let (low, high) = (first.saturating_sub(1), (last + 1).min(15));
        let mut around = Around {
            low,
            numbers: vec![0; WIDTH * WIDTH * 16 * (high - low + 1)],
        };
        for up in low..=high {
            for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
                if (x, z) == (0, 0) {
                    if let Some((_, own)) = sections.iter().find(|(own, _)| *own == up) {
                        around.put([x, z], up, own);
                    }
                    continue;
                }
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_possible_wrap,
                    reason = "below 16"
                )]
                let at = foot.offset([x, up as i32, z]);
                let number = self.kinds.grid().number(at);
                if number.is_some_and(|number| self.kinds.may_have(number, counts_around))
                    && let Some(numbers) = self.numbers(at)?
                {
                    around.put([x, z], up, &numbers);
                }
            }
        }
        Ok(around)
    }

    /// The data of the blocks of a stack that says what they are, with nothing else in it. What is
    /// only a part of the block now has no data any more.
    fn entities(
        &mut self,
        foot: SectionPos,
        sections: &[(usize, Numbers)],
    ) -> Result<Vec<Tag>, FormatError> {
        let mut entities = Vec::new();
        while let Some((at, data)) = self.parts.block_entities.get(self.entity) {
            let section = at.section();
            if (section.x, section.z, section.y & !15) != (foot.x, foot.z, foot.y) {
                break;
            }
            let number = self.entity;
            self.entity += 1;
            let up = (section.y & 15).unsigned_abs() as usize;
            let own = sections.iter().find(|(own, _)| *own == up);
            let kind = own.map_or(0, |(_, numbers)| kind(numbers[at.index().get()]));
            let (id, fields): (_, &[&str]) = match kind {
                NOTE_BLOCK => ("minecraft:noteblock", &["note", "powered"]),
                26 => ("minecraft:bed", &["color"]),
                FLOWER_POT => ("minecraft:flower_pot", &["Item", "Data"]),
                144 => ("minecraft:skull", &["SkullType", "Rot"]),
                176 | 177 => ("minecraft:banner", &["Base"]),
                _ => continue,
            };
            let place = [at.x & 15, at.y & 255, at.z & 15];
            let data = data.decode(LIMITS)?;
            let kept = fields.iter().filter_map(|&name| {
                let value = data.get(name)?;
                let is_small = match value {
                    Tag::Byte(_) | Tag::Short(_) | Tag::Int(_) => true,
                    Tag::String(text) => text.len() <= LONGEST_ITEM,
                    _ => false,
                };
                is_small.then(|| (Box::from(name), value.clone()))
            });
            let mut entity: Compound = kept.collect();
            entity.insert("id", Tag::String(id.to_owned()));
            for (name, at) in ["x", "y", "z"].into_iter().zip(place) {
                entity.insert(name, Tag::Int(at));
            }
            entities.push(Tag::Compound(entity));
            if [NOTE_BLOCK, FLOWER_POT].contains(&kind) {
                self.parts.renew(number, Some(EncodedCompound::empty()))?;
            }
        }
        Ok(entities)
    }

    /// Puts the states of a stack into the clipboard.
    fn take(&mut self, named: Named) -> Result<(), FormatError> {
        for (up, mut states) in named.sections {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_possible_wrap,
                reason = "below 16"
            )]
            let at = named.foot.offset([0, up as i32, 0]);
            let number = self.kinds.grid().number(at).ok_or(FormatError::Damaged)?;
            states.compact();
            for &state in states.palette() {
                if state != StateId::KEEP && !self.known.contains_key(&state) {
                    self.known.insert(state, self.parts.number_state(state)?);
                }
            }
            let numbers = &mut self.buffers[0];
            let number_of = |state| self.known.get(&state).copied().unwrap_or(self.air);
            numbers.map_from(&mut states, number_of);
            self.parts.blocks.put_section(number, numbers)?;
        }
        self.unknown_names.extend(named.unknown);
        self.done += 1;
        Ok(())
    }
}

impl Stack {
    /// The stack as the game has stored a chunk before 1.13.
    fn record(&self, version: DataVersion) -> Result<Vec<u8>, FormatError> {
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
        let level = compound([
            ("xPos", Tag::Int(0)),
            ("zPos", Tag::Int(0)),
            ("TerrainPopulated", Tag::Byte(1)),
            ("LightPopulated", Tag::Byte(1)),
            ("Sections", Tag::List(sections.collect())),
            ("TileEntities", Tag::List(self.entities.clone())),
            ("Entities", Tag::List(Vec::new())),
        ]);
        let chunk = compound([
            ("DataVersion", Tag::Int(version.0)),
            ("Level", Tag::Compound(level)),
        ]);
        let mut bytes = Vec::new();
        write_named("", &chunk, &mut bytes)?;
        Ok(bytes)
    }

    fn upgrade(&self, origin: &Origin) -> Result<Named, FormatError> {
        let upgraded = origin.chunk(&self.record(origin.version())?)?;
        let read = upgraded_blocks(&upgraded, &self.states);
        let unread = || FormatError::UpgradeRefused("the answer cannot be read".to_owned());
        let (mut all, unknown) = read.map_err(|_| unread())?;
        let distances = self.around.as_ref().map(Around::distances);
        let mut sections = Vec::with_capacity(self.sections.len());
        for (up, numbers) in &self.sections {
            let own = all.iter().position(|(y, _)| usize::try_from(*y) == Ok(*up));
            let (_, mut blocks) = all.swap_remove(own.ok_or_else(unread)?);
            if let (Some(around), Some(distances)) = (&self.around, &distances) {
                self.join(*up, numbers, &mut blocks, (around, distances));
            }
            sections.push((*up, blocks));
        }
        Ok(Named {
            foot: self.foot,
            sections,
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
    type Done = Result<Named, FormatError>;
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
        Err(FormatError::UpgradeRefused(why))
    }
}

impl Around {
    /// Where a block of the stack is.
    const fn place(&self, up: usize, block: BlockIndex) -> usize {
        let at = block.get();
        let (x, z, y) = (at & 15, at >> 4 & 15, at >> 8);
        let y = (up - self.low) * 16 + y;
        (y * WIDTH + z + MARGIN) * WIDTH + x + MARGIN
    }

    /// Takes what counts of a section of the stack, or of one beside it in the direction `[x, z]`.
    fn put(&mut self, beside: [i32; 2], up: usize, numbers: &Numbers) {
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
