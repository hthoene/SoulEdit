//! Everything a section holds, and a store of reused buffers for it.

use super::Section;
use crate::common::biome::BiomeId;
use crate::common::nbt::EncodedCompound;
use crate::common::pos::BlockIndex;
use crate::common::state::StateId;

/// Blocks, block entities and biomes of one section of a chunk.
///
/// The same type is read from the world and written to it. When written, blocks and biomes that
/// are "keep" stay as they are.
#[derive(Clone, Debug)]
pub struct SectionContent {
    /// The section's height in its chunk, in sections.
    pub y: i32,
    /// The block states.
    pub blocks: Section,
    /// The block entities, each at most once per block. When written, each one replaces the whole
    /// data at its block; blocks that change without one get fresh data.
    pub block_entities: Vec<BlockEntity>,
    /// The biome of each block; `None` if biomes are neither read nor written.
    pub biomes: Option<Section<BiomeId>>,
}

/// The data of a block entity, such as a chest's items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockEntity {
    /// Its block in the section.
    pub block: BlockIndex,
    /// Its data with the type (`id`) but without a position.
    pub data: EncodedCompound,
}

impl SectionContent {
    /// The content that changes nothing when it is written.
    pub fn keep(y: i32) -> Self {
        Self {
            y,
            blocks: Section::uniform(StateId::KEEP),
            block_entities: Vec::new(),
            biomes: None,
        }
    }

    /// Turns it into [`keep`](Self::keep) without giving memory for blocks back.
    pub fn reset(&mut self, y: i32) {
        self.y = y;
        self.blocks.fill(StateId::KEEP);
        self.block_entities.clear();
        self.biomes = None;
    }
}

/// Section buffers for reuse, so that work in the steady state allocates nothing. Each worker has
/// its own, without a lock.
#[derive(Debug)]
pub struct SectionPool {
    free: Vec<SectionContent>,
    limit: usize,
}

impl SectionPool {
    /// An empty pool that keeps at most `limit` buffers of up to 8 KiB and frees what comes on top.
    pub const fn new(limit: usize) -> Self {
        Self {
            free: Vec::new(),
            limit,
        }
    }

    /// A buffer that holds [`SectionContent::keep`].
    pub fn take(&mut self, y: i32) -> SectionContent {
        match self.free.pop() {
            Some(mut content) => {
                content.reset(y);
                content
            }
            None => SectionContent::keep(y),
        }
    }

    /// Takes back a buffer that is no longer needed.
    pub fn give(&mut self, content: SectionContent) {
        if self.free.len() < self.limit {
            self.free.push(content);
        }
    }
}
