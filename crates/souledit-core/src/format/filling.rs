//! Sections that a file fills piece by piece, as small as when they are done.
//!
//! They hold the file's own numbers, because the names of the numbers may stand behind them. If
//! the memory has no room for all of them, some wait on disk until they are needed again.

use std::collections::VecDeque;
use std::io;

use super::FormatError;
use crate::clipboard::{Grid, Room, Swap};
use crate::common::bytes::Bytes;
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, SECTION_BLOCKS, SectionPos};
use crate::common::section::{BlockSet, Section};
use crate::engine::Permit;

/// What stands for a block the file does not name. No number of a file is that large.
pub const NOTHING: u16 = u16::MAX;

/// A box of numbers on their way from a file.
#[derive(Debug)]
pub struct Filling {
    bounds: BlockBox,
    grid: Grid,
    sections: Vec<Part>,
    permit: Permit,
    room: Room,
    /// Sections that take memory, those first that have been there longest. A file goes through a
    /// box row by row, so these are not needed for a while.
    here: VecDeque<usize>,
    /// Made for the first one that does not fit into the memory.
    swap: Option<Swap>,
    /// Places in it that are free again, for each of the three wider forms.
    free: [Vec<u64>; 3],
    /// How far [`append`](Self::append) is.
    whole: Rows,
}

/// A box that is filled with the next numbers first along x, then z, then y.
#[derive(Clone, Copy, Debug)]
pub struct Rows {
    bounds: BlockBox,
    /// How many blocks have come.
    done: u64,
    /// This number leaves alone what is there already.
    weak: Option<u16>,
}

impl Rows {
    /// Nothing yet of a box. `weak` is a number that only counts where nothing is so far.
    pub const fn new(bounds: BlockBox, weak: Option<u16>) -> Self {
        Self {
            bounds,
            done: 0,
            weak,
        }
    }

    /// The box.
    pub const fn bounds(&self) -> &BlockBox {
        &self.bounds
    }

    /// How many blocks are still to come.
    pub fn left(&self) -> u64 {
        self.bounds.volume() - self.done
    }

    /// Whether all blocks of a section that are in `all` come with these rows.
    fn fill_section(&self, section: SectionPos, all: &BlockBox) -> bool {
        let (min, max) = (self.bounds.min(), self.bounds.max());
        let corner = section.block(BlockIndex::at(0, 0, 0));
        let within = |corner: i32, all: [i32; 2], own: [i32; 2]| {
            own[0] <= corner.max(all[0]) && own[1] >= (corner | 15).min(all[1])
        };
        let (from, to) = (all.min(), all.max());
        within(corner.x, [from.x, to.x], [min.x, max.x])
            && within(corner.y, [from.y, to.y], [min.y, max.y])
            && within(corner.z, [from.z, to.z], [min.z, max.z])
    }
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
    /// On disk, in the form with this number.
    Away(usize, u64),
}

/// The bytes that each of the wider forms takes on disk.
const ON_DISK: [usize; 3] = [
    2 + 32 + SECTION_BLOCKS / 2,
    2 + 512 + SECTION_BLOCKS,
    SECTION_BLOCKS * 2,
];

impl Filling {
    /// An empty box. Fails if the memory has no room for the list of its sections.
    pub fn new(bounds: BlockBox, room: Room) -> Result<Self, FormatError> {
        let grid = Grid::of(&bounds);
        let count = grid.count().ok_or(FormatError::MemoryFull)?;
        let mut permit = room.memory.take(0);
        if !room.take_list(&mut permit, count.saturating_mul(size_of::<Part>())) {
            return Err(FormatError::MemoryFull);
        }
        Ok(Self {
            bounds,
            grid,
            sections: vec![Part::Empty; count],
            permit,
            room,
            here: VecDeque::new(),
            swap: None,
            free: Default::default(),
            whole: Rows::new(bounds, None),
        })
    }

    /// An empty one for the same box.
    pub fn another(&self) -> Result<Self, FormatError> {
        Self::new(self.bounds, self.room.clone())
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
        self.whole.left() == 0
    }

    /// Takes the next numbers of the whole box, first along x, then z, then y.
    pub fn append(&mut self, numbers: &[u16]) -> Result<(), FormatError> {
        let mut whole = self.whole;
        let appended = self.append_to(&mut whole, numbers);
        self.whole = whole;
        appended
    }

    /// Takes the next numbers of a box in this one.
    pub fn append_to(&mut self, rows: &mut Rows, mut numbers: &[u16]) -> Result<(), FormatError> {
        let [width, _, length] = rows.bounds.size().map(u64::from);
        let min = rows.bounds.min();
        if numbers.len() as u64 > rows.left() {
            return Err(FormatError::Damaged);
        }
        let is_whole = rows.bounds == self.bounds;
        while !numbers.is_empty() {
            let (row, x) = (rows.done / width, rows.done % width);
            let at = min.offset([x, row / length, row % length].map(steps));
            let until_edge = 16 - (at.x & 15).unsigned_abs() as usize;
            let left = usize::try_from(width - x).unwrap_or(usize::MAX);
            let count = until_edge.min(left).min(numbers.len());
            let (run, rest) = numbers.split_at(count);
            if let Some(weak) = rows.weak {
                self.put_over(at, run, weak)?;
            } else if is_whole || rows.fill_section(at.section(), &self.bounds) {
                self.put(at, run, run[0])?;
            } else {
                self.put(at, run, NOTHING)?;
            }
            rows.done += count as u64;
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

    /// Puts numbers in a row of a section, `weak` only where nothing is.
    fn put_over(&mut self, at: BlockPos, run: &[u16], weak: u16) -> Result<(), FormatError> {
        let place = self.grid.number(at.section());
        let place = place.ok_or(FormatError::Damaged)?;
        self.bring(place)?;
        let mut merged = [weak; 16];
        let there = (at.index().get()..).map(|block| self.sections[place].get(block));
        for ((into, &number), there) in merged.iter_mut().zip(run).zip(there) {
            *into = if number == weak && there != NOTHING {
                there
            } else {
                number
            };
        }
        self.put(at, &merged[..run.len().min(16)], NOTHING)
    }

    /// Takes a section back from disk if it is there.
    fn bring(&mut self, place: usize) -> Result<(), FormatError> {
        if let Part::Away(form, at) = self.sections[place] {
            let part = self.fetch(form, at)?;
            self.free[form].push(at);
            self.reserve(part.bytes(), place)?;
            self.here.push_back(place);
            self.sections[place] = part;
        }
        Ok(())
    }

    /// Puts numbers in a row of a section. If they are the first of the section, `first` is what
    /// it is filled with.
    fn put(&mut self, at: BlockPos, run: &[u16], first: u16) -> Result<(), FormatError> {
        let place = self.grid.number(at.section());
        let place = place.ok_or(FormatError::Damaged)?;
        self.bring(place)?;
        if let part @ Part::Empty = &mut self.sections[place] {
            *part = Part::Uniform(first);
        }
        if let Part::Uniform(only) = &self.sections[place]
            && run.iter().all(|number| number == only)
        {
            return Ok(());
        }
        let start = at.index().get();
        for (block, &number) in (start..).zip(run) {
            while !self.sections[place].set(block, number) {
                let part = &mut self.sections[place];
                let before = part.bytes();
                part.widen();
                let more = part.bytes().saturating_sub(before);
                if before == 0 && more > 0 {
                    self.here.push_back(place);
                }
                self.reserve(more, place)?;
            }
        }
        Ok(())
    }

    /// Takes memory for a section, and puts others on disk if there is none.
    fn reserve(&mut self, bytes: usize, place: usize) -> Result<(), FormatError> {
        while !self.permit.grow(bytes, self.room.spare) {
            if !self.put_away(Some(place))? {
                if self.room.vault.is_none() {
                    return Err(FormatError::MemoryFull);
                }
                // The only one here. Others may fill the memory, but this has to go on.
                self.permit.add(bytes);
                break;
            }
        }
        Ok(())
    }

    /// Puts the section on disk that has been in the memory longest. `false` if there is none but
    /// the one at `in_use`, or no disk.
    pub fn put_away(&mut self, in_use: Option<usize>) -> Result<bool, FormatError> {
        let Some(vault) = &self.room.vault else {
            return Ok(false);
        };
        for _ in 0..self.here.len() {
            let Some(place) = self.here.pop_front() else {
                break;
            };
            if Some(place) == in_use {
                self.here.push_back(place);
                continue;
            }
            let part = &self.sections[place];
            let Some((form, bytes)) = part.to_disk() else {
                // It was taken meanwhile.
                continue;
            };
            let swap = match &mut self.swap {
                Some(swap) => swap,
                swap => swap.insert(Swap::new(vault, self.room.max_file)?),
            };
            let at = swap.write(self.free[form].pop(), &bytes)?;
            self.permit.shrink(part.bytes());
            self.sections[place] = Part::Away(form, at);
            return Ok(true);
        }
        Ok(false)
    }

    fn fetch(&self, form: usize, at: u64) -> io::Result<Part> {
        let mut bytes = vec![0; ON_DISK[form]];
        let swap = self.swap.as_ref().ok_or(io::ErrorKind::NotFound)?;
        swap.read(at, &mut bytes)?;
        let part = Part::from_disk(form, &bytes);
        part.ok_or_else(|| io::Error::other("sections came back damaged"))
    }

    /// Whether a section can have a block with a number that `matches`. What is on disk can.
    pub fn may_have(&self, number: usize, matches: impl Fn(u16) -> bool) -> bool {
        match self.sections.get(number) {
            None | Some(Part::Empty) => false,
            Some(Part::Uniform(only)) => matches(*only),
            Some(Part::Half(palette, _) | Part::Byte(palette, _)) => {
                palette.iter().any(|&number| matches(number))
            }
            Some(Part::Full(_) | Part::Away(..)) => true,
        }
    }

    /// Forgets a section.
    pub fn forget(&mut self, number: usize) {
        if let Some(part) = self.sections.get_mut(number) {
            let part = std::mem::replace(part, Part::Empty);
            self.permit.shrink(part.bytes());
            if let Part::Away(form, at) = part {
                self.free[form].push(at);
            }
        }
    }

    /// Puts a whole section in place of what is there.
    pub fn put_section(
        &mut self,
        number: usize,
        section: &mut Section<u16>,
    ) -> Result<(), FormatError> {
        section.compact();
        self.forget(number);
        let part = Part::of(section);
        self.reserve(part.bytes(), number)?;
        let place = self.sections.get_mut(number).ok_or(FormatError::Damaged)?;
        if part.bytes() > 0 {
            self.here.push_back(number);
        }
        *place = part;
        Ok(())
    }

    /// Unpacks a section and forgets it. Blocks outside of the box become [`NOTHING`]. `false` if
    /// nothing has arrived for it.
    pub fn take(&mut self, number: usize, into: &mut Section<u16>) -> io::Result<bool> {
        let Some(part) = self.sections.get_mut(number) else {
            return Ok(false);
        };
        let part = std::mem::replace(part, Part::Empty);
        self.permit.shrink(part.bytes());
        self.unpack(&part, number, into)
    }

    /// Unpacks a section.
    pub fn copy(&self, number: usize, into: &mut Section<u16>) -> io::Result<bool> {
        match self.sections.get(number) {
            Some(part) => self.unpack(part, number, into),
            None => Ok(false),
        }
    }

    fn unpack(&self, part: &Part, number: usize, into: &mut Section<u16>) -> io::Result<bool> {
        match part {
            Part::Empty => return Ok(false),
            Part::Away(form, at) => {
                return self.unpack(&self.fetch(*form, *at)?, number, into);
            }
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
        Ok(true)
    }
}

impl Part {
    /// A section in the narrowest form. Its palette holds each number once.
    fn of(section: &Section<u16>) -> Self {
        let palette = section.palette();
        let Some(places) = section.indices() else {
            return palette
                .first()
                .map_or(Self::Empty, |&only| Self::Uniform(only));
        };
        #[allow(clippy::cast_possible_truncation, reason = "at most 256 numbers")]
        let place = |at: usize| places[at] as u8;
        match palette.len() {
            0..=16 => {
                let mut own = Vec::with_capacity(16);
                own.extend_from_slice(palette);
                let both = |at: usize| place(2 * at) | place(2 * at + 1) << 4;
                Self::Half(own, Box::new(std::array::from_fn(both)))
            }
            17..=256 => {
                let mut own = Vec::with_capacity(256);
                own.extend_from_slice(palette);
                Self::Byte(own, Box::new(std::array::from_fn(place)))
            }
            _ => {
                let number = |at: usize| palette[usize::from(places[at])];
                Self::Full(Box::new(std::array::from_fn(number)))
            }
        }
    }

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
            Self::Empty | Self::Away(..) => return false,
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

    /// The number of a block, [`NOTHING`] for one on disk.
    fn get(&self, block: usize) -> u16 {
        match self {
            Self::Empty | Self::Away(..) => NOTHING,
            Self::Uniform(only) => *only,
            Self::Half(palette, packed) => {
                palette[usize::from(packed[block / 2] >> (block % 2 * 4) & 15)]
            }
            Self::Byte(palette, packed) => palette[usize::from(packed[block])],
            Self::Full(numbers) => numbers[block],
        }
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
            widest @ (Self::Full(_) | Self::Away(..)) => widest,
        };
    }

    /// The number of a wider form and its bytes, as [`from_disk`](Self::from_disk) reads them.
    fn to_disk(&self) -> Option<(usize, Vec<u8>)> {
        let mut out = Vec::new();
        let mut start = |palette: &Vec<u16>, most: usize| {
            let count = u16::try_from(palette.len()).unwrap_or(u16::MAX);
            out.extend_from_slice(&count.to_le_bytes());
            out.extend(palette.iter().flat_map(|number| number.to_le_bytes()));
            out.resize(2 + 2 * most, 0);
        };
        let form = match self {
            Self::Empty | Self::Uniform(_) | Self::Away(..) => return None,
            Self::Half(palette, packed) => {
                start(palette, 16);
                out.extend_from_slice(&**packed);
                0
            }
            Self::Byte(palette, packed) => {
                start(palette, 256);
                out.extend_from_slice(&**packed);
                1
            }
            Self::Full(numbers) => {
                out.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
                2
            }
        };
        Some((form, out))
    }

    fn from_disk(form: usize, bytes: &[u8]) -> Option<Self> {
        let mut bytes = Bytes(bytes);
        let mut start = |most: usize| {
            let count = usize::from(bytes.u16()?).min(most);
            let mut palette = Vec::with_capacity(most);
            let mut numbers = Bytes(bytes.take(2 * most)?);
            for _ in 0..count {
                palette.push(numbers.u16()?);
            }
            Some(palette)
        };
        Some(match form {
            0 => Self::Half(start(16)?, Box::new(bytes.array()?)),
            1 => Self::Byte(start(256)?, Box::new(bytes.array()?)),
            _ => {
                let mut numbers = Box::new([0; SECTION_BLOCKS]);
                for number in &mut *numbers {
                    *number = bytes.u16()?;
                }
                Self::Full(numbers)
            }
        })
    }

    /// The memory it takes besides its place in the list.
    const fn bytes(&self) -> usize {
        match self {
            Self::Empty | Self::Uniform(_) | Self::Away(..) => 0,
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
    use std::sync::Arc;

    use super::*;
    use crate::common::testing::Rng;
    use crate::engine::Memory;

    fn filling(bounds: BlockBox) -> Filling {
        Filling::new(bounds, Room::of(Arc::new(Memory::new(1 << 24)))).unwrap()
    }

    fn all(filling: &mut Filling) -> impl FnMut(BlockPos) -> u16 {
        let grid = filling.grid();
        let sections: Vec<_> = (0..grid.count().unwrap())
            .map(|number| {
                let mut section = Section::uniform(NOTHING);
                let is_there = filling.take(number, &mut section).unwrap();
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
        let room = Room::of(Arc::clone(&memory));
        assert!(Filling::new(huge, room.clone()).is_err());
        let wide = BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(2047, 15, 63));
        let mut filling = Filling::new(wide, room).unwrap();
        let mixed: Vec<u16> = (0..2048).map(|x| x % 2).collect();
        let filled = (0..64).try_for_each(|_| filling.append(&mixed));
        assert!(matches!(filled, Err(FormatError::MemoryFull)));
        drop(filling);
        assert_eq!(memory.used(), 0);
    }
}
