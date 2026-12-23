//! Positions of blocks, sections and chunks, boxes of blocks, and the order of the blocks in a
//! section.

/// Blocks along one edge of a section.
pub const SECTION_EDGE: usize = 16;
/// Blocks in a section.
pub const SECTION_BLOCKS: usize = SECTION_EDGE * SECTION_EDGE * SECTION_EDGE;

/// A block in a world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockPos {
    /// East.
    pub x: i32,
    /// Up.
    pub y: i32,
    /// South.
    pub z: i32,
}

/// A section: a cube of 16 blocks per edge. Its coordinates are those of its blocks divided by 16.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SectionPos {
    /// East.
    pub x: i32,
    /// Up.
    pub y: i32,
    /// South.
    pub z: i32,
}

/// A chunk: a column of sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChunkPos {
    /// East.
    pub x: i32,
    /// South.
    pub z: i32,
}

/// The place of a block in its section, in the server's order: `(y * 16 + z) * 16 + x`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockIndex(u16);

/// A box of whole blocks, both corners included. It always holds at least one block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockBox {
    min: BlockPos,
    max: BlockPos,
}

impl BlockPos {
    /// A block by its coordinates.
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    /// The section that holds the block.
    pub const fn section(self) -> SectionPos {
        SectionPos {
            x: self.x >> 4,
            y: self.y >> 4,
            z: self.z >> 4,
        }
    }

    /// The block's place in its section.
    pub const fn index(self) -> BlockIndex {
        BlockIndex::at(self.x, self.y, self.z)
    }

    /// The block `offset` away (x, y, z); stops at the edge of the number range.
    #[must_use]
    pub const fn offset(self, offset: [i32; 3]) -> Self {
        Self {
            x: self.x.saturating_add(offset[0]),
            y: self.y.saturating_add(offset[1]),
            z: self.z.saturating_add(offset[2]),
        }
    }
}

impl SectionPos {
    /// A section by its coordinates.
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    /// The section `steps` sections away (x, y, z); stops at the edge of the number range.
    #[must_use]
    pub const fn offset(self, steps: [i32; 3]) -> Self {
        Self {
            x: self.x.saturating_add(steps[0]),
            y: self.y.saturating_add(steps[1]),
            z: self.z.saturating_add(steps[2]),
        }
    }

    /// The chunk that holds the section.
    pub const fn chunk(self) -> ChunkPos {
        ChunkPos {
            x: self.x,
            z: self.z,
        }
    }

    /// The block at `index` of this section.
    pub const fn block(self, index: BlockIndex) -> BlockPos {
        let i = index.0 as i32;
        BlockPos {
            x: self.x << 4 | i & 15,
            y: self.y << 4 | i >> 8,
            z: self.z << 4 | i >> 4 & 15,
        }
    }

    /// The blocks of this section.
    pub const fn bounds(self) -> BlockBox {
        BlockBox {
            min: self.block(BlockIndex(0)),
            max: self.block(BlockIndex(4095)),
        }
    }
}

impl ChunkPos {
    /// A chunk by its coordinates.
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    /// The section of this chunk at height `y` (in sections).
    pub const fn section(self, y: i32) -> SectionPos {
        SectionPos {
            x: self.x,
            y,
            z: self.z,
        }
    }
}

impl BlockIndex {
    /// The index of a block by its coordinates, in the world or in its section.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "three masked groups of four bits make a number from 0 to 4095"
    )]
    pub const fn at(x: i32, y: i32, z: i32) -> Self {
        Self(((y & 15) << 8 | (z & 15) << 4 | (x & 15)) as u16)
    }

    /// The index for a number below [`SECTION_BLOCKS`].
    #[allow(clippy::cast_possible_truncation, reason = "checked to be below 4096")]
    pub const fn new(index: usize) -> Option<Self> {
        if index < SECTION_BLOCKS {
            Some(Self(index as u16))
        } else {
            None
        }
    }

    /// All blocks of a section, in order.
    pub fn all() -> impl ExactSizeIterator<Item = BlockIndex> {
        (0..4096).map(BlockIndex)
    }

    /// As a number below [`SECTION_BLOCKS`].
    pub const fn get(self) -> usize {
        self.0 as usize
    }
}

impl BlockBox {
    /// The box between two opposite corners, in any order.
    pub fn new(a: BlockPos, b: BlockPos) -> Self {
        Self {
            min: BlockPos::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)),
            max: BlockPos::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)),
        }
    }

    /// The corner with the lowest coordinates.
    pub const fn min(&self) -> BlockPos {
        self.min
    }

    /// The corner with the highest coordinates.
    pub const fn max(&self) -> BlockPos {
        self.max
    }

    /// Blocks along x, y and z.
    pub const fn size(&self) -> [u32; 3] {
        // Any two `i32` are less than 2^32 apart; only the box over the whole range saturates.
        [
            self.max.x.abs_diff(self.min.x).saturating_add(1),
            self.max.y.abs_diff(self.min.y).saturating_add(1),
            self.max.z.abs_diff(self.min.z).saturating_add(1),
        ]
    }

    /// The number of blocks, at most `u64::MAX`.
    pub fn volume(&self) -> u64 {
        let [x, y, z] = self.size().map(u64::from);
        x.saturating_mul(y).saturating_mul(z)
    }

    /// Whether the block lies inside.
    pub const fn contains(&self, pos: BlockPos) -> bool {
        self.min.x <= pos.x
            && pos.x <= self.max.x
            && self.min.y <= pos.y
            && pos.y <= self.max.y
            && self.min.z <= pos.z
            && pos.z <= self.max.z
    }

    /// The common part of two boxes.
    pub fn intersection(&self, other: &Self) -> Option<Self> {
        let min = BlockPos::new(
            self.min.x.max(other.min.x),
            self.min.y.max(other.min.y),
            self.min.z.max(other.min.z),
        );
        let max = BlockPos::new(
            self.max.x.min(other.max.x),
            self.max.y.min(other.max.y),
            self.max.z.min(other.max.z),
        );
        (min.x <= max.x && min.y <= max.y && min.z <= max.z).then_some(Self { min, max })
    }

    /// The smallest box around both.
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        Self {
            min: BlockPos::new(
                self.min.x.min(other.min.x),
                self.min.y.min(other.min.y),
                self.min.z.min(other.min.z),
            ),
            max: BlockPos::new(
                self.max.x.max(other.max.x),
                self.max.y.max(other.max.y),
                self.max.z.max(other.max.z),
            ),
        }
    }

    /// The box with `by` more blocks on each side.
    #[must_use]
    pub const fn grown(&self, by: u32) -> Self {
        Self {
            min: BlockPos {
                x: self.min.x.saturating_sub_unsigned(by),
                y: self.min.y.saturating_sub_unsigned(by),
                z: self.min.z.saturating_sub_unsigned(by),
            },
            max: BlockPos {
                x: self.max.x.saturating_add_unsigned(by),
                y: self.max.y.saturating_add_unsigned(by),
                z: self.max.z.saturating_add_unsigned(by),
            },
        }
    }

    /// The chunks the box touches, row by row from the lowest corner.
    pub fn chunks(&self) -> impl Iterator<Item = ChunkPos> + use<> {
        let (min, max) = (self.min.section(), self.max.section());
        (min.z..=max.z).flat_map(move |z| (min.x..=max.x).map(move |x| ChunkPos { x, z }))
    }

    /// The heights of the sections the box touches.
    pub const fn section_heights(&self) -> std::ops::RangeInclusive<i32> {
        self.min.y >> 4..=self.max.y >> 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_found_again_through_section_and_index() {
        for pos in [
            BlockPos::new(0, 0, 0),
            BlockPos::new(-1, -64, 17),
            BlockPos::new(29_999_999, 319, -30_000_000),
        ] {
            assert_eq!(pos.section().block(pos.index()), pos);
        }
    }

    #[test]
    fn indices_count_x_first_then_z_then_y() {
        let at = |x, y, z| BlockIndex::at(x, y, z).get();
        assert_eq!(
            [at(1, 0, 0), at(0, 0, 1), at(0, 1, 0), at(-1, -1, -1)],
            [1, 16, 256, 4095]
        );
    }

    #[test]
    fn a_section_has_4096_blocks_in_ascending_order() {
        let all: Vec<usize> = BlockIndex::all().map(BlockIndex::get).collect();
        assert_eq!(all, (0..SECTION_BLOCKS).collect::<Vec<_>>());
        assert_eq!(BlockIndex::new(SECTION_BLOCKS), None);
    }

    #[test]
    fn a_box_includes_both_corners() {
        let area = BlockBox::new(BlockPos::new(3, 5, -1), BlockPos::new(-1, 5, 2));
        assert_eq!((area.size(), area.volume()), ([5, 1, 4], 20));
        assert!(area.contains(area.min()) && area.contains(area.max()));
        assert!(!area.contains(BlockPos::new(4, 5, 0)));
    }

    #[test]
    fn boxes_meet_only_where_they_share_blocks() {
        let one = SectionPos::new(0, 0, 0).bounds();
        assert_eq!(one.intersection(&SectionPos::new(1, 0, 0).bounds()), None);
        let shared = one
            .grown(1)
            .intersection(&SectionPos::new(1, 0, 0).bounds());
        assert_eq!(shared.map(|b| b.size()), Some([1, 16, 16]));
    }

    #[test]
    fn a_box_across_the_whole_number_range_does_not_overflow() {
        let all = BlockBox::new(
            BlockPos::new(i32::MIN, i32::MIN, i32::MIN),
            BlockPos::new(i32::MAX, i32::MAX, i32::MAX),
        );
        assert_eq!(all.grown(5), all);
        assert_eq!(all.volume(), u64::MAX);
    }

    #[test]
    fn a_box_lists_each_chunk_it_touches_once() {
        let area = BlockBox::new(BlockPos::new(-1, 0, 0), BlockPos::new(16, 40, 15));
        let chunks: Vec<_> = area.chunks().map(|c| (c.x, c.z)).collect();
        assert_eq!(chunks, [(-1, 0), (0, 0), (1, 0)]);
        assert_eq!(area.section_heights(), 0..=2);
    }
}
