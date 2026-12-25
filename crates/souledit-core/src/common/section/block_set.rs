//! Sets of the blocks in a section.

use std::ops::Range;

use crate::common::pos::{
    BlockBox, BlockIndex, BlockPos, SECTION_BLOCKS, SECTION_EDGE, SectionPos,
};
use crate::common::state::Direction;

/// The blocks with x = 0 in a word.
const WEST_FACE: u64 = 0x0001_0001_0001_0001;

/// A set of blocks of one section, one bit per block in index order. "And", "or" and "not" are 64
/// machine words.
#[derive(Clone, PartialEq, Eq)]
pub struct BlockSet {
    words: [u64; 64],
}

impl BlockSet {
    /// No block.
    pub const EMPTY: Self = Self { words: [0; 64] };
    /// Every block.
    pub const FULL: Self = Self { words: [!0; 64] };

    /// The blocks whose place `matches`.
    pub fn from_indices(indices: &[u16; SECTION_BLOCKS], matches: impl Fn(u16) -> bool) -> Self {
        let mut set = Self::FULL;
        set.retain(indices, matches);
        set
    }

    /// Keeps the blocks whose place `matches`. Without a branch per block, so simple conditions
    /// compile to vector code; 64 blocks without one in the set are skipped.
    pub(super) fn retain(
        &mut self,
        indices: &[u16; SECTION_BLOCKS],
        matches: impl Fn(u16) -> bool,
    ) {
        for (word, blocks) in self.words.iter_mut().zip(indices.as_chunks::<64>().0) {
            if *word == 0 {
                continue;
            }
            let hits = blocks.map(|i| u8::from(matches(i)));
            let mut found = 0;
            for (at, eight) in hits.as_chunks::<8>().0.iter().enumerate() {
                // Collects the lowest bit of each of the eight bytes in the top byte.
                let bits = u64::from_le_bytes(*eight).wrapping_mul(0x0102_0408_1020_4080) >> 56;
                found |= bits << (at * 8);
            }
            *word &= found;
        }
    }

    /// The part of `area` that lies in `section`.
    pub fn from_box(section: SectionPos, area: &BlockBox) -> Self {
        let mut set = Self::EMPTY;
        let Some(part) = section.bounds().intersection(area) else {
            return set;
        };
        let (min, max) = (part.min(), part.max());
        let row = (u16::MAX << (min.x & 15)) & (u16::MAX >> (15 - (max.x & 15)));
        for y in min.y..=max.y {
            for z in min.z..=max.z {
                set.set_row(BlockIndex::at(0, y, z), row);
            }
        }
        set
    }

    /// The blocks with these numbers, in whole rows: both ends are multiples of 16.
    pub fn from_rows(numbers: Range<usize>) -> Self {
        let mut set = Self::EMPTY;
        for first in numbers.step_by(SECTION_EDGE).filter_map(BlockIndex::new) {
            set.set_row(first, u16::MAX);
        }
        set
    }

    /// Whether the block is in the set.
    pub const fn contains(&self, block: BlockIndex) -> bool {
        self.words[block.get() >> 6] >> (block.get() & 63) & 1 == 1
    }

    /// Adds a block.
    pub const fn insert(&mut self, block: BlockIndex) {
        self.words[block.get() >> 6] |= 1 << (block.get() & 63);
    }

    /// Takes a block out.
    pub const fn remove(&mut self, block: BlockIndex) {
        self.words[block.get() >> 6] &= !(1 << (block.get() & 63));
    }

    /// The 16 blocks along x that `block` belongs to, the lowest bit being x = 0.
    #[allow(clippy::cast_possible_truncation, reason = "takes 16 of the 64 bits")]
    pub const fn row(&self, block: BlockIndex) -> u16 {
        (self.words[block.get() >> 6] >> (block.get() & 0x30)) as u16
    }

    /// Replaces the 16 blocks along x that `block` belongs to.
    pub const fn set_row(&mut self, block: BlockIndex, row: u16) {
        let shift = block.get() & 0x30;
        let word = &mut self.words[block.get() >> 6];
        *word = *word & !(0xffff << shift) | (row as u64) << shift;
    }

    /// Whether no block is in the set.
    pub fn is_empty(&self) -> bool {
        self.words.iter().fold(0, |all, word| all | word) == 0
    }

    /// Whether every block is in the set.
    pub fn is_full(&self) -> bool {
        self.words.iter().fold(!0, |all, word| all & word) == !0
    }

    /// The number of blocks.
    pub fn count(&self) -> u32 {
        self.words.iter().map(|word| word.count_ones()).sum()
    }

    /// Keeps only blocks that are in `other` too.
    pub fn intersect(&mut self, other: &Self) {
        self.combine(other, |a, b| a & b);
    }

    /// Adds the blocks of `other`.
    pub fn unite(&mut self, other: &Self) {
        self.combine(other, |a, b| a | b);
    }

    /// Takes out the blocks of `other`.
    pub fn subtract(&mut self, other: &Self) {
        self.combine(other, |a, b| a & !b);
    }

    /// Adds the blocks of `other` that are not in the set and takes out those that are.
    pub fn toggle(&mut self, other: &Self) {
        self.combine(other, |a, b| a ^ b);
    }

    /// Turns the set into the blocks that were not in it.
    pub fn invert(&mut self) {
        for word in &mut self.words {
            *word = !*word;
        }
    }

    fn combine(&mut self, other: &Self, with: impl Fn(u64, u64) -> u64) {
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            *word = with(*word, *other);
        }
    }

    /// Adds the blocks of `source` moved by `offset` (x, y, z); what leaves the section is
    /// dropped. For a set across section borders call it once per section that reaches in, with
    /// the distance of that section (a multiple of 16) added to the offset.
    pub fn unite_moved(&mut self, source: &Self, offset: [i32; 3]) {
        let [dx, dy, dz] = offset;
        if [dx, dy, dz].iter().any(|d| d.unsigned_abs() >= 16) {
            return;
        }
        let inside = |to: &i32| (0..16).contains(to);
        for y in (0..16).filter(|y| inside(&(y - dy))) {
            for z in (0..16).filter(|z| inside(&(z - dz))) {
                let row = source.row(BlockIndex::at(0, y - dy, z - dz));
                let moved = if dx >= 0 { row << dx } else { row >> -dx };
                let to = BlockIndex::at(0, y, z);
                self.set_row(to, self.row(to) | moved);
            }
        }
    }

    /// The blocks one step further in a direction; what leaves the section is dropped, see
    /// [`leaving`](Self::leaving).
    #[must_use]
    pub fn stepped(&self, to: Direction) -> Self {
        let from = &self.words;
        // Four words are a layer of equal y, 16 bits a row of equal z.
        Self::from_words(std::array::from_fn(|at| match to {
            Direction::Up => at.checked_sub(4).map_or(0, |below| from[below]),
            Direction::Down => from.get(at + 4).copied().unwrap_or(0),
            Direction::South => from[at] << 16 | if at % 4 > 0 { from[at - 1] >> 48 } else { 0 },
            Direction::North => from[at] >> 16 | if at % 4 < 3 { from[at + 1] << 48 } else { 0 },
            Direction::East => from[at] << 1 & !WEST_FACE,
            Direction::West => from[at] >> 1 & !(WEST_FACE << 15),
        }))
    }

    /// The blocks that a step in a direction takes out of the section, at their places in the
    /// next section.
    #[must_use]
    pub fn leaving(&self, to: Direction) -> Self {
        let from = &self.words;
        Self::from_words(std::array::from_fn(|at| match to {
            Direction::Up if at < 4 => from[at + 60],
            Direction::Down if at >= 60 => from[at - 60],
            Direction::South if at % 4 == 0 => from[at + 3] >> 48,
            Direction::North if at % 4 == 3 => from[at - 3] << 48,
            Direction::East => from[at] >> 15 & WEST_FACE,
            Direction::West => (from[at] & WEST_FACE) << 15,
            _ => 0,
        }))
    }

    /// The first `most` blocks in index order.
    #[must_use]
    pub fn first(&self, most: u32) -> Self {
        let mut left = most;
        Self::from_words(self.words.map(|word| {
            let mut kept = word;
            while kept.count_ones() > left {
                kept &= !(1 << kept.ilog2());
            }
            left -= kept.count_ones();
            kept
        }))
    }

    /// The blocks in index order.
    pub fn iter(&self) -> impl Iterator<Item = BlockIndex> + '_ {
        self.words.iter().enumerate().flat_map(|(at, &word)| {
            let mut rest = word;
            std::iter::from_fn(move || {
                let bit = (rest != 0).then(|| rest.trailing_zeros() as usize)?;
                rest &= rest - 1;
                BlockIndex::new(at * 64 + bit)
            })
        })
    }

    /// The rows along x with blocks in the set: the place of the first block of each, and its
    /// position in the world for the section `at`.
    pub fn rows(&self, at: SectionPos) -> impl Iterator<Item = (usize, BlockPos)> + '_ {
        BlockIndex::all()
            .step_by(SECTION_EDGE)
            .filter(|&first| self.row(first) != 0)
            .map(move |first| (first.get(), at.block(first)))
    }

    /// The smallest box around the blocks, for the section `at`; `None` without any.
    #[allow(
        clippy::cast_possible_wrap,
        reason = "numbers of bits and rows in a section"
    )]
    pub fn extent(&self, at: SectionPos) -> Option<BlockBox> {
        let (mut columns, mut rows, mut layers) = (0_u64, 0_u16, 0_u16);
        for (y, layer) in self.words.as_chunks::<4>().0.iter().enumerate() {
            for (z, word) in layer.iter().enumerate() {
                columns |= word;
                for row in 0..4 {
                    rows |= u16::from(word >> (row * 16) & 0xffff != 0) << (z * 4 + row);
                }
            }
            layers |= u16::from(layer.iter().any(|&word| word != 0)) << y;
        }
        let columns = columns | columns >> 32;
        let columns = columns | columns >> 16;
        #[allow(clippy::cast_possible_truncation, reason = "all rows are joined there")]
        let columns = columns as u16;
        if columns == 0 {
            return None;
        }
        let first = at.bounds().min();
        let low = [columns, layers, rows].map(|bits| bits.trailing_zeros() as i32);
        let high = [columns, layers, rows].map(|bits| 15 - bits.leading_zeros() as i32);
        Some(BlockBox::new(first.offset(low), first.offset(high)))
    }

    /// The set as words of 64 blocks in index order.
    pub const fn words(&self) -> &[u64; 64] {
        &self.words
    }

    /// The set from its [`words`](Self::words).
    pub const fn from_words(words: [u64; 64]) -> Self {
        Self { words }
    }

    /// The set with these bytes: 512, the lowest one of each word first.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (words, []) = bytes.as_chunks() else {
            return None;
        };
        let words: &[[u8; 8]; 64] = words.try_into().ok()?;
        Some(Self::from_words(words.map(u64::from_le_bytes)))
    }
}

impl std::fmt::Debug for BlockSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "BlockSet({} of {SECTION_BLOCKS}", self.count())?;
        if let Some(first) = self.iter().next() {
            let [x, y, z] = [0, 8, 4].map(|shift| first.get() >> shift & (SECTION_EDGE - 1));
            write!(f, ", first at {x} {y} {z}")?;
        }
        f.write_str(")")
    }
}

impl FromIterator<BlockIndex> for BlockSet {
    fn from_iter<I: IntoIterator<Item = BlockIndex>>(blocks: I) -> Self {
        let mut set = Self::EMPTY;
        for block in blocks {
            set.insert(block);
        }
        set
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::BlockPos;
    use crate::common::testing::Rng;

    fn random(rng: &mut Rng) -> BlockSet {
        BlockIndex::all().filter(|_| rng.below(3) == 0).collect()
    }

    #[test]
    fn set_operations_equal_those_on_single_blocks() {
        let mut rng = Rng::new(1);
        let (a, b) = (random(&mut rng), random(&mut rng));
        let [mut and, mut or, mut without, mut xor, mut not] = [(); 5].map(|()| a.clone());
        and.intersect(&b);
        or.unite(&b);
        without.subtract(&b);
        xor.toggle(&b);
        not.invert();
        for i in BlockIndex::all() {
            let (in_a, in_b) = (a.contains(i), b.contains(i));
            assert_eq!(and.contains(i), in_a && in_b);
            assert_eq!(or.contains(i), in_a || in_b);
            assert_eq!(without.contains(i), in_a && !in_b);
            assert_eq!(xor.contains(i), in_a != in_b);
            assert_eq!(not.contains(i), !in_a);
        }
        assert_eq!(a.count() + not.count(), 4096);
        assert_eq!(a.iter().collect::<BlockSet>(), a);
        for most in [0, 1, 700, 4096] {
            let first: BlockSet = a.iter().take(most).collect();
            assert_eq!(a.first(u32::try_from(most).unwrap()), first);
        }
    }

    #[test]
    fn a_box_covers_exactly_its_blocks() {
        let area = BlockBox::new(BlockPos::new(-3, 14, 5), BlockPos::new(20, 17, 9));
        for section in [
            SectionPos::new(-1, 0, 0),
            SectionPos::new(0, 1, 0),
            SectionPos::new(1, 0, 0),
            SectionPos::new(1, 0, 1),
        ] {
            let set = BlockSet::from_box(section, &area);
            for i in BlockIndex::all() {
                assert_eq!(set.contains(i), area.contains(section.block(i)));
            }
        }
        let all = BlockSet::from_box(SectionPos::new(0, 1, 0), &area.grown(99));
        assert!(all.is_full() && !all.is_empty());
    }

    #[test]
    fn steps_equal_moves_by_one() {
        let set = random(&mut Rng::new(3));
        for to in Direction::ALL {
            let offset = to.offset();
            let mut inside = BlockSet::EMPTY;
            inside.unite_moved(&set, offset);
            assert_eq!(set.stepped(to), inside, "{to:?}");
            let mut outside = BlockSet::EMPTY;
            outside.unite_moved(&set, offset.map(|d| d - 16 * d));
            assert_eq!(set.leaving(to), outside, "{to:?}");
        }
    }

    #[test]
    fn moved_sets_join_across_section_borders() {
        let mut rng = Rng::new(2);
        let (here, above) = (random(&mut rng), random(&mut rng));
        for offset in [[0, -1, 0], [3, -5, -7], [-15, 0, 15], [0, -16, 0]] {
            let mut moved = BlockSet::EMPTY;
            moved.unite_moved(&here, offset);
            let [dx, dy, dz] = offset;
            moved.unite_moved(&above, [dx, dy + 16, dz]);
            for i in BlockIndex::all() {
                let from = SectionPos::new(0, 0, 0).block(i).offset([-dx, -dy, -dz]);
                let expected = match (from.section().x, from.section().y, from.section().z) {
                    (0, 0, 0) => here.contains(from.index()),
                    (0, 1, 0) => above.contains(from.index()),
                    _ => false,
                };
                assert_eq!(moved.contains(i), expected, "{offset:?} {from:?}");
            }
        }
    }
}
