//! Sections that a file fills piece by piece, as small as when they are done.
//!
//! They hold the file's own numbers, because the names of the numbers may stand behind them.

use std::sync::Arc;

use super::FormatError;
use crate::clipboard::Grid;
use crate::common::pos::{BlockBox, BlockPos, SECTION_BLOCKS};
use crate::common::section::{BlockSet, Section};
use crate::engine::{Memory, Permit};

/// What stands for a block the file does not name. No number of a file is that large.
pub const NOTHING: u16 = u16::MAX;

/// A box of numbers on their way from a file.
#[derive(Debug)]
pub struct Filling {
    bounds: BlockBox,
    grid: Grid,
    sections: Vec<Part>,
    permit: Permit,
    /// Bytes that may be used beyond the bound of the memory.
    spare: usize,
    /// How many blocks [`append`](Self::append) has got.
    appended: u64,
}

/// A section. The palettes hold each number once.
#[derive(Clone, Debug)]
enum Part {
    /// Nothing has arrived.
    Empty,
    /// All that has arrived is the same.
    Uniform(u16),
    /// Up to 16 numbers, two blocks per byte, the first in the low half.
    Half(Vec<u16>, Box<[u8; SECTION_BLOCKS / 2]>),
    /// Up to 256 numbers.
    Byte(Vec<u16>, Box<[u8; SECTION_BLOCKS]>),
    /// The numbers themselves.
    Full(Box<[u16; SECTION_BLOCKS]>),
}

impl Filling {
    /// An empty box. Fails if the memory has no room for it.
    pub fn new(bounds: BlockBox, memory: &Arc<Memory>, spare: usize) -> Result<Self, FormatError> {
        let grid = Grid::of(&bounds);
        let count = grid.count().ok_or(FormatError::MemoryFull)?;
        let mut permit = memory.take(0);
        if !permit.grow(count.saturating_mul(size_of::<Part>()), spare) {
            return Err(FormatError::MemoryFull);
        }
        Ok(Self {
            bounds,
            grid,
            sections: vec![Part::Empty; count],
            permit,
            spare,
            appended: 0,
        })
    }

    /// The box.
    pub const fn bounds(&self) -> &BlockBox {
        &self.bounds
    }

    /// Its sections.
    pub const fn grid(&self) -> Grid {
        self.grid
    }

    /// Whether [`append`](Self::append) has got every block.
    pub fn is_whole(&self) -> bool {
        self.appended == self.bounds.volume()
    }

    /// Takes the next numbers, first along x, then z, then y.
    pub fn append(&mut self, mut numbers: &[u16]) -> Result<(), FormatError> {
        let [width, _, length] = self.bounds.size().map(u64::from);
        let min = self.bounds.min();
        if self.appended.saturating_add(numbers.len() as u64) > self.bounds.volume() {
            return Err(FormatError::Damaged);
        }
        while !numbers.is_empty() {
            let (row, x) = (self.appended / width, self.appended % width);
            let at = min.offset([x, row / length, row % length].map(steps));
            let until_edge = 16 - (at.x & 15).unsigned_abs() as usize;
            let left = usize::try_from(width - x).unwrap_or(usize::MAX);
            let count = until_edge.min(left).min(numbers.len());
            let (run, rest) = numbers.split_at(count);
            self.put(at, run, run[0])?;
            self.appended += count as u64;
            numbers = rest;
        }
        Ok(())
    }

    /// Sets a single block; the others of its section are [`NOTHING`] until they come.
    pub fn set(&mut self, at: BlockPos, number: u16) -> Result<(), FormatError> {
        if !self.bounds.contains(at) {
            return Err(FormatError::Damaged);
        }
        self.put(at, &[number], NOTHING)
    }

    /// Puts numbers in a row of a section. If they are the first of the section, `first` is what
    /// it is filled with.
    fn put(&mut self, at: BlockPos, run: &[u16], first: u16) -> Result<(), FormatError> {
        let place = self.grid.number(at.section());
        let place = place.ok_or(FormatError::Damaged)?;
        let part = &mut self.sections[place];
        if let Part::Empty = part {
            *part = Part::Uniform(first);
        }
        if let Part::Uniform(only) = part
            && run.iter().all(|number| number == only)
        {
            return Ok(());
        }
        let start = at.index().get();
        for (block, &number) in (start..).zip(run) {
            while !part.set(block, number) {
                let before = part.bytes();
                part.widen();
                let more = part.bytes().saturating_sub(before);
                if !self.permit.grow(more, self.spare) {
                    return Err(FormatError::MemoryFull);
                }
            }
        }
        Ok(())
    }

    /// Unpacks a section and forgets it. Blocks outside of the box become [`NOTHING`]. `false` if
    /// nothing has arrived for it.
    pub fn take(&mut self, number: usize, into: &mut Section<u16>) -> bool {
        let Some(part) = self.sections.get_mut(number) else {
            return false;
        };
        let part = std::mem::replace(part, Part::Empty);
        self.permit.shrink(part.bytes());
        self.unpack(&part, number, into)
    }

    /// Unpacks a section.
    pub fn copy(&self, number: usize, into: &mut Section<u16>) -> bool {
        let part = self.sections.get(number);
        part.is_some_and(|part| self.unpack(part, number, into))
    }

    fn unpack(&self, part: &Part, number: usize, into: &mut Section<u16>) -> bool {
        match part {
            Part::Empty => return false,
            Part::Uniform(number) => into.fill(*number),
            Part::Half(palette, packed) => {
                into.replace(palette, |at| packed[at / 2] >> (at % 2 * 4) & 15);
            }
            Part::Byte(palette, packed) => into.replace(palette, |at| packed[at]),
            Part::Full(numbers) => {
                let each: Vec<u16> = (0..).take(numbers.len()).collect();
                // Every block has an entry of its own, so nothing can be wrong with them.
                let _ = into.load(&numbers[..], &each);
            }
        }
        let inside = BlockSet::from_box(self.grid.section(number), &self.bounds);
        if !inside.is_full() {
            let mut outside = inside;
            outside.invert();
            into.fill_set(&outside, NOTHING);
        }
        true
    }
}

impl Part {
    /// Sets a block; `false` if the form is too narrow for one more number.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "places in a palette of 16 or 256 numbers"
    )]
    fn set(&mut self, block: usize, number: u16) -> bool {
        let entry = |palette: &mut Vec<u16>, most: usize| {
            if let Some(place) = palette.iter().position(|&known| known == number) {
                return Some(place as u8);
            }
            (palette.len() < most).then(|| {
                palette.push(number);
                (palette.len() - 1) as u8
            })
        };
        match self {
            Self::Empty => return false,
            Self::Uniform(only) => return *only == number,
            Self::Half(palette, packed) => {
                let Some(place) = entry(palette, 16) else {
                    return false;
                };
                let (byte, shift) = (&mut packed[block / 2], block % 2 * 4);
                *byte = *byte & !(15 << shift) | place << shift;
            }
            Self::Byte(palette, packed) => {
                let Some(place) = entry(palette, 256) else {
                    return false;
                };
                packed[block] = place;
            }
            Self::Full(numbers) => numbers[block] = number,
        }
        true
    }

    /// Changes to the next wider form.
    fn widen(&mut self) {
        *self = match std::mem::replace(self, Self::Empty) {
            Self::Empty => Self::Uniform(NOTHING),
            Self::Uniform(only) => {
                let mut palette = Vec::with_capacity(16);
                palette.push(only);
                Self::Half(palette, Box::new([0; SECTION_BLOCKS / 2]))
            }
            Self::Half(mut palette, packed) => {
                palette.reserve_exact(240);
                let place = |at: usize| packed[at / 2] >> (at % 2 * 4) & 15;
                Self::Byte(palette, Box::new(std::array::from_fn(place)))
            }
            Self::Byte(palette, packed) => {
                let number = |at: usize| palette[usize::from(packed[at])];
                Self::Full(Box::new(std::array::from_fn(number)))
            }
            full @ Self::Full(_) => full,
        };
    }

    /// The memory it takes besides its place in the list.
    const fn bytes(&self) -> usize {
        match self {
            Self::Empty | Self::Uniform(_) => 0,
            Self::Half(..) => SECTION_BLOCKS / 2 + 32,
            Self::Byte(..) => SECTION_BLOCKS + 512,
            Self::Full(_) => SECTION_BLOCKS * 2,
        }
    }
}

/// A distance inside of a box.
fn steps(count: u64) -> i32 {
    i32::try_from(count).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::Rng;

    fn filling(bounds: BlockBox) -> Filling {
        Filling::new(bounds, &Arc::new(Memory::new(1 << 24)), 0).unwrap()
    }

    fn all(filling: &mut Filling) -> impl FnMut(BlockPos) -> u16 {
        let grid = filling.grid();
        let sections: Vec<_> = (0..grid.count().unwrap())
            .map(|number| {
                let mut section = Section::uniform(NOTHING);
                let is_there = filling.take(number, &mut section);
                is_there.then_some(section)
            })
            .collect();
        move |at| {
            let section = &sections[grid.number(at.section()).unwrap()];
            section.as_ref().map_or(NOTHING, |s| s.get(at.index()))
        }
    }

    #[test]
    fn appended_blocks_lie_where_the_order_says() {
        for (seed, kinds) in [(1, 1), (2, 2), (3, 17), (4, 300), (5, 5000)] {
            let mut rng = Rng::new(seed);
            let bounds = BlockBox::new(BlockPos::new(-5, 3, 9), BlockPos::new(30, 20, 25));
            let volume = usize::try_from(bounds.volume()).unwrap();
            let numbers: Vec<u16> = (0..volume)
                .map(|_| u16::try_from(rng.below(kinds)).unwrap())
                .collect();
            let mut filling = filling(bounds);
            let mut rest = &numbers[..];
            while !rest.is_empty() {
                assert!(!filling.is_whole());
                let count = (rng.below(90) as usize).min(rest.len());
                filling.append(&rest[..count]).unwrap();
                rest = &rest[count..];
            }
            assert!(filling.is_whole());
            assert!(matches!(filling.append(&[0]), Err(FormatError::Damaged)));
            let mut found = all(&mut filling);
            let mut expected = numbers.iter();
            for y in 3..=20 {
                for z in 9..=25 {
                    for x in -5..=30 {
                        let number = found(BlockPos::new(x, y, z));
                        assert_eq!(Some(&number), expected.next(), "{kinds}: {x} {y} {z}");
                    }
                }
            }
            assert_eq!(found(BlockPos::new(-6, 3, 9)), NOTHING);
        }
    }

    #[test]
    fn single_blocks_leave_the_others_empty() {
        let bounds = BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(40, 5, 5));
        let mut filling = filling(bounds);
        filling.set(BlockPos::new(1, 2, 3), 7).unwrap();
        assert!(filling.set(BlockPos::new(41, 0, 0), 7).is_err());
        let mut found = all(&mut filling);
        assert_eq!(found(BlockPos::new(1, 2, 3)), 7);
        assert_eq!(found(BlockPos::new(1, 2, 4)), NOTHING);
        assert_eq!(found(BlockPos::new(20, 2, 3)), NOTHING);
    }

    #[test]
    fn a_box_that_does_not_fit_into_the_memory_is_refused() {
        let memory = Arc::new(Memory::new(1 << 16));
        let huge = BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(65534, 65534, 65534));
        assert!(Filling::new(huge, &memory, 0).is_err());
        let wide = BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(2047, 15, 63));
        let mut filling = Filling::new(wide, &memory, 0).unwrap();
        let mixed: Vec<u16> = (0..2048).map(|x| x % 2).collect();
        let filled = (0..64).try_for_each(|_| filling.append(&mixed));
        assert!(matches!(filled, Err(FormatError::MemoryFull)));
        drop(filling);
        assert_eq!(memory.used(), 0);
    }
}
