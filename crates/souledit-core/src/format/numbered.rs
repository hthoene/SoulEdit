//! Finds out what the numbers of blocks from before Minecraft 1.13 are now.
//!
//! The box is cut into stacks of 16 × 16 blocks, up to 256 high, and each goes to the server as a
//! chunk of the overworld, on several workers. See [`Stack`](crate::upgrade::Stack).

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use super::FormatError;
use super::filling::{Filling, NOTHING};
use super::parts::Parts;
use crate::common::nbt::{EncodedCompound, Tag};
use crate::common::pos::{BlockIndex, SECTION_BLOCKS, SectionPos};
use crate::common::section::Section;
use crate::common::state::StateId;
use crate::entity::LIMITS;
use crate::upgrade::{Around, Named, Numbers, Queue, Stack, Telling};
use crate::upgrade::{
    counts_around, fill_pots, has_no_data_now, is_joining, is_missing, kind, looks_around,
};

/// As many stacks as are looked at to find one with blocks.
const LOOKED_AT: usize = 64;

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
            if is_missing(whole) {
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
            is_around |= has(looks_around);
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
            biomes: None,
            // Of another one the chunk would only have other heights.
            dimension: "minecraft:overworld",
            is_converted: false,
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
        let mut around = Around::new(sections);
        for up in around.heights() {
            for [x, z] in Around::sides() {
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
            let Some(telling) = Telling::of(kind) else {
                continue;
            };
            entities.push(telling.part(*at, &data.decode(LIMITS)?));
            if has_no_data_now(kind) {
                self.parts.renew(number, Some(EncodedCompound::empty()))?;
            }
        }
        fill_pots(sections, &mut entities);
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
