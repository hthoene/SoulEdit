//! A clipboard as it is saved: turned, and counted from its lowest corner.

use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;

use super::{FormatError, SECTIONS};
use crate::clipboard::{Content, HeldClipboard, Packed};
use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::nbt::EncodedCompound;
use crate::common::pos::{BlockIndex, BlockPos, SectionPos};
use crate::common::section::{PackedContent, Section};
use crate::common::state::{Axis, StateId, StateTable};
use crate::entity::{LIMITS, Way, ints};
use crate::world::Entity;

/// The turned blocks of a clipboard, with the number of each state.
#[derive(Debug)]
pub struct View {
    held: HeldClipboard,
    axes: [(Axis, i32, i32); 3],
    /// The block states of this server.
    pub states: Arc<StateTable>,
    /// Its biomes.
    pub biomes: Arc<BiomeTable>,
    /// When the file is made, in milliseconds since 1970.
    pub time_ms: i64,
    /// Blocks along x, y and z.
    pub size: [u32; 3],
    /// The lowest corner at the original place.
    pub corner: BlockPos,
    /// The lowest corner seen from the place where the clipboard is pasted.
    pub offset: [i32; 3],
    /// How many blocks have each state of the clipboard, before it is turned; the last number is
    /// for positions without a block.
    counts: Vec<u64>,
    /// Sections that are counted.
    counted: usize,
    /// Sections from disk that were needed last. Those of a row each have a place of their own,
    /// because the next rows go through the same ones.
    read: RefCell<Vec<Option<Read>>>,
}

/// A section that was read from disk.
type Read = (SectionPos, Arc<PackedContent>);

/// The numbers a file gives to states or biomes, the most frequent first.
#[derive(Debug)]
pub struct Numbering {
    /// What the numbers stand for.
    pub values: Vec<u16>,
    /// The number of each value, by its place in the counts.
    numbers: Vec<u16>,
    /// How many blocks have each number.
    pub counts: Vec<u64>,
}

impl View {
    /// The blocks of a clipboard that is filled and has only quarter turns.
    pub fn new(
        held: HeldClipboard,
        states: Arc<StateTable>,
        biomes: Arc<BiomeTable>,
        time_ms: i64,
    ) -> Result<Self, FormatError> {
        held.clipboard.content().map_err(FormatError::NoContent)?;
        let origin = held.clipboard.origin();
        let bounds = held.bounds_at(origin);
        let corner = bounds.min();
        let own = held.clipboard.bounds().size();
        let longest = own.into_iter().max().unwrap_or(1) as usize / 16 + 2;
        Ok(Self {
            axes: held.axes(),
            counts: vec![0; states.states().count() + 1],
            counted: 0,
            read: RefCell::new(vec![None; longest]),
            time_ms,
            size: bounds.size(),
            corner,
            offset: [
                corner.x.saturating_sub(origin.x),
                corner.y.saturating_sub(origin.y),
                corner.z.saturating_sub(origin.z),
            ],
            held,
            states,
            biomes,
        })
    }

    /// The sections. There are some, [`new`](Self::new) has checked it.
    pub fn content(&self) -> Result<&Content, FormatError> {
        let content = self.held.clipboard.content();
        content.map_err(FormatError::NoContent)
    }

    /// Positions of the box.
    pub fn volume(&self) -> u64 {
        self.held.clipboard.bounds().volume()
    }

    /// The block that lies where the clipboard is pasted, at its original place.
    pub fn origin(&self) -> BlockPos {
        self.held.clipboard.origin()
    }

    /// Counts the states of a few sections; `true` when all are done.
    pub(super) fn count(&mut self) -> Result<bool, FormatError> {
        let content = self.held.clipboard.content();
        let content = content.map_err(FormatError::NoContent)?;
        let grid = content.grid();
        let mut section = Section::uniform(StateId::KEEP);
        for number in (self.counted..grid.count().unwrap_or(0)).take(SECTIONS) {
            self.counted += 1;
            let Some(packed) = content.section(grid.section(number))? else {
                continue;
            };
            packed.blocks.unpack(&mut section);
            let palette = section.palette();
            let mut counts = vec![0_u32; palette.len()];
            match section.indices() {
                Some(indices) => indices.iter().for_each(|&i| counts[usize::from(i)] += 1),
                None => counts[0] = 4096,
            }
            for (state, count) in palette.iter().zip(counts) {
                count_one(&mut self.counts, state.get(), count.into());
            }
        }
        Ok(Some(self.counted) == grid.count())
    }

    /// The turned state of a block of the clipboard.
    pub fn turned(&self, state: StateId) -> StateId {
        self.states.turned(state, self.held.pose.turn())
    }

    /// Numbers for the turned states that occur. `nothing` stands for positions without a block;
    /// without one they get no number and are not counted.
    pub fn numbering(&self, nothing: Option<StateId>) -> Result<Numbering, FormatError> {
        // Sections without any block are not counted, and others count what lies outside.
        let without = self.volume().saturating_sub(self.content()?.blocks());
        let last = self.counts.len() - 1;
        let counts = self.counts.iter().enumerate().map(|(place, &count)| {
            let is_block = place < last;
            match nothing {
                _ if is_block => count,
                Some(_) => without,
                None => 0,
            }
        });
        Ok(Numbering::new(counts, |number| match number {
            Some(number) => {
                let state = StateId::new(number.into()).unwrap_or(StateId::KEEP);
                self.turned(state).get()
            }
            None => nothing.unwrap_or(StateId::KEEP).get(),
        }))
    }

    /// Goes along a row of the turned box and calls `see` with each block and its section, which
    /// is `None` if it holds nothing.
    pub fn row(
        &self,
        [y, z]: [u32; 2],
        along: Range<u32>,
        mut see: impl FnMut(Option<&PackedContent>, BlockIndex),
    ) -> Result<(), FormatError> {
        let mut at = [0; 3];
        let place = |(axis, start, step): (Axis, i32, i32), steps: u32| {
            (axis as usize, start + step * steps.cast_signed())
        };
        for (from, steps) in [(self.axes[1], y), (self.axes[2], z)] {
            let (axis, there) = place(from, steps);
            at[axis] = there;
        }
        let mut last = None;
        let mut section = None;
        for x in along {
            let (axis, there) = place(self.axes[0], x);
            at[axis] = there;
            let block = BlockPos::new(at[0], at[1], at[2]);
            if last != Some(there >> 4) {
                last = Some(there >> 4);
                section = self.packed(block.section())?;
            }
            see(section.as_deref(), block.index());
        }
        Ok(())
    }

    /// A section, from the place where those from disk are kept if it is one.
    fn packed(&self, at: SectionPos) -> Result<Option<Packed<'_>>, FormatError> {
        let low = self.content()?.grid().low;
        let steps = [(at.x, low.x), (at.y, low.y), (at.z, low.z)];
        let steps = steps.map(|(at, low)| at.abs_diff(low) as usize);
        let mut read = self.read.borrow_mut();
        let place = steps.iter().sum::<usize>() % read.len();
        if let Some((_, known)) = read[place].as_ref().filter(|(known, _)| *known == at) {
            return Ok(Some(Packed::There(Arc::clone(known))));
        }
        let section = self.content()?.section(at)?;
        if let Some(Packed::There(new)) = &section {
            read[place] = Some((at, Arc::clone(new)));
        }
        Ok(section)
    }

    /// The entities, turned, with places counted from the lowest corner of the turned box. Their
    /// data has their ids, by which one can lead another.
    pub fn entities(&self) -> Result<Vec<Entity>, FormatError> {
        let origin = self.origin();
        let way = Way {
            pose: self.held.pose,
            from: origin,
            to: origin,
            area: self.held.clipboard.bounds(),
            ids: None,
        };
        let corner = [self.corner.x, self.corner.y, self.corner.z].map(f64::from);
        let mut entities = way.take(&self.content()?.entities()?)?;
        for entity in &mut entities {
            entity.pos = std::array::from_fn(|axis| entity.pos[axis] - corner[axis]);
            let mut data = entity.data.decode(LIMITS)?;
            data.insert("UUID", ints(entity.uuid));
            entity.data = EncodedCompound::new(&data)?;
        }
        Ok(entities)
    }

    /// How many sections there are.
    pub fn sections(&self) -> usize {
        let grid = self.content().ok().map(Content::grid);
        grid.and_then(|grid| grid.count()).unwrap_or(0)
    }

    /// The section with a number and its corner, `None` if it holds nothing.
    pub fn section(&self, number: usize) -> Result<Option<(Packed<'_>, BlockPos)>, FormatError> {
        let content = self.content()?;
        let at = content.grid().section(number);
        let section = content.section(at)?;
        Ok(section.map(|section| (section, at.bounds().min())))
    }

    /// Where a block of the clipboard lies, counted from the lowest corner of the turned box.
    pub fn place(&self, block: BlockPos) -> [i32; 3] {
        let origin = self.origin();
        let from = [block.x - origin.x, block.y - origin.y, block.z - origin.z];
        let turned = self.held.pose.offset(from);
        std::array::from_fn(|axis| turned[axis] - self.offset[axis])
    }

    /// The block entities of a section with their places.
    pub fn block_entities(
        &self,
        (packed, corner): (Packed<'_>, BlockPos),
    ) -> Vec<([i32; 3], EncodedCompound)> {
        let place = move |block: BlockIndex| self.place(corner.section().block(block));
        let entities = packed.entities.iter();
        let all = entities.map(move |entity| (place(entity.block), entity.data.clone()));
        all.collect()
    }

    /// The biome of a block, "keep" if it is not known.
    pub fn biome(section: Option<&PackedContent>, block: BlockIndex) -> BiomeId {
        let biomes = section.and_then(|packed| packed.biomes.as_ref());
        biomes.map_or(BiomeId::KEEP, |biomes| biomes.get(block))
    }
}

impl Numbering {
    /// Numbers what is counted at least once, by what `value` makes of it: of its place in the
    /// counts, `None` for the last one.
    pub fn new(
        counts: impl ExactSizeIterator<Item = u64>,
        value: impl Fn(Option<u16>) -> u16,
    ) -> Self {
        let mut numbers = vec![u16::MAX; counts.len()];
        let last = counts.len().saturating_sub(1);
        let mut found = Vec::new();
        for (place, count) in counts.enumerate().filter(|(_, count)| *count > 0) {
            let number = u16::try_from(place).ok().filter(|_| place < last);
            found.push((value(number), count, place));
        }
        // Two of them can have become the same.
        found.sort_unstable();
        let mut values: Vec<(u64, u16)> = Vec::new();
        for &(value, count, _) in &found {
            match values.last_mut() {
                Some((total, same)) if *same == value => *total += count,
                _ => values.push((count, value)),
            }
        }
        values.sort_unstable_by(|a, b| b.cmp(a));
        let mut places: Vec<(u16, u16)> = (0..)
            .zip(&values)
            .map(|(number, &(_, value))| (value, number))
            .collect();
        places.sort_unstable();
        for (value, _, place) in found {
            if let Ok(at) = places.binary_search_by_key(&value, |&(value, _)| value) {
                numbers[place] = places[at].1;
            }
        }
        Self {
            values: values.iter().map(|&(_, value)| value).collect(),
            counts: values.iter().map(|&(count, _)| count).collect(),
            numbers,
        }
    }

    /// The number of a value that was counted; the largest value stands for "nothing".
    pub fn of(&self, value: u16) -> u16 {
        let last = self.numbers.len() - 1;
        self.numbers[usize::from(value).min(last)]
    }
}

/// Counts blocks with a value; whatever has no place counts as "nothing", the last one.
pub fn count_one(counts: &mut [u64], value: u16, blocks: u64) {
    let last = counts.len() - 1;
    counts[usize::from(value).min(last)] += blocks;
}
