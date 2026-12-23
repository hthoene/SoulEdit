//! Positions of blocks, sections and chunks, and the order of the blocks in a section.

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

impl BlockPos {
    /// The section that holds the block.
    pub const fn section(self) -> SectionPos {
        SectionPos {
            x: self.x >> 4,
            y: self.y >> 4,
            z: self.z >> 4,
        }
    }

    /// The block's place in its section.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "three masked groups of four bits make a number from 0 to 4095"
    )]
    pub const fn index(self) -> BlockIndex {
        BlockIndex(((self.y & 15) << 8 | (self.z & 15) << 4 | (self.x & 15)) as u16)
    }
}

impl SectionPos {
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
}

impl BlockIndex {
    /// All blocks of a section, in order.
    pub fn all() -> impl ExactSizeIterator<Item = BlockIndex> {
        (0..4096).map(BlockIndex)
    }

    /// As a number below [`SECTION_BLOCKS`].
    pub const fn get(self) -> usize {
        self.0 as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_found_again_through_section_and_index() {
        for pos in [
            BlockPos { x: 0, y: 0, z: 0 },
            BlockPos {
                x: -1,
                y: -64,
                z: 17,
            },
            BlockPos {
                x: 29_999_999,
                y: 319,
                z: -30_000_000,
            },
        ] {
            assert_eq!(pos.section().block(pos.index()), pos);
        }
    }

    #[test]
    fn indices_count_x_first_then_z_then_y() {
        let at = |x, y, z| BlockPos { x, y, z }.index().get();
        assert_eq!(
            [at(1, 0, 0), at(0, 0, 1), at(0, 1, 0), at(-1, -1, -1)],
            [1, 16, 256, 4095]
        );
    }

    #[test]
    fn a_section_has_4096_blocks_in_ascending_order() {
        let all: Vec<usize> = BlockIndex::all().map(BlockIndex::get).collect();
        assert_eq!(all, (0..SECTION_BLOCKS).collect::<Vec<_>>());
    }
}
