//! Sets of the blocks in a section.

use crate::common::pos::{BlockBox, BlockIndex, SECTION_BLOCKS, SECTION_EDGE, SectionPos};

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

    /// The blocks whose place `matches`. Without a branch per block, so simple conditions compile
    /// to vector code.
    pub(super) fn from_indices(
        indices: &[u16; SECTION_BLOCKS],
        matches: impl Fn(u16) -> bool,
    ) -> Self {
        let mut set = Self::EMPTY;
        for (word, blocks) in set.words.iter_mut().zip(indices.as_chunks::<64>().0) {
            let hits = blocks.map(|i| u8::from(matches(i)));
            for (at, eight) in hits.as_chunks::<8>().0.iter().enumerate() {
                // Collects the lowest bit of each of the eight bytes in the top byte.
                let bits = u64::from_le_bytes(*eight).wrapping_mul(0x0102_0408_1020_4080) >> 56;
                *word |= bits << (at * 8);
            }
        }
        set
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

    /// The set as words of 64 blocks in index order.
    pub const fn words(&self) -> &[u64; 64] {
        &self.words
    }

    /// The set from its [`words`](Self::words).
    pub const fn from_words(words: [u64; 64]) -> Self {
        Self { words }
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
        let [mut and, mut or, mut without, mut not] = [(); 4].map(|()| a.clone());
        and.intersect(&b);
        or.unite(&b);
        without.subtract(&b);
        not.invert();
        for i in BlockIndex::all() {
            let (in_a, in_b) = (a.contains(i), b.contains(i));
            assert_eq!(and.contains(i), in_a && in_b);
            assert_eq!(or.contains(i), in_a || in_b);
            assert_eq!(without.contains(i), in_a && !in_b);
            assert_eq!(not.contains(i), !in_a);
        }
        assert_eq!(a.count() + not.count(), 4096);
        assert_eq!(a.iter().collect::<BlockSet>(), a);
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
