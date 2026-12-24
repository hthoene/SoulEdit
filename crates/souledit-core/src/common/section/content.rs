//! Everything a section holds, and a store of reused buffers for it.

use super::{BlockSet, Section};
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
    /// The buffer of `biomes` while it is not used.
    pub(crate) spare_biomes: Option<Section<BiomeId>>,
}

/// The data of a block entity, such as a chest's items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockEntity {
    /// Its block in the section.
    pub block: BlockIndex,
    /// Its data with the type (`id`) but without a position. Data to be written may leave the
    /// type out, since the block decides it.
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
            spare_biomes: None,
        }
    }

    /// The biomes to be written, "keep" everywhere at first.
    pub fn biomes_mut(&mut self) -> &mut Section<BiomeId> {
        let spare = &mut self.spare_biomes;
        self.biomes.get_or_insert_with(|| {
            let mut biomes = spare
                .take()
                .unwrap_or_else(|| Section::uniform(BiomeId::KEEP));
            biomes.fill(BiomeId::KEEP);
            biomes
        })
    }

    /// Where biomes are to be written that `old` does not have.
    pub fn differing_biomes(&self, old: &Self) -> BlockSet {
        let Some(new) = &self.biomes else {
            return BlockSet::EMPTY;
        };
        let mut set = new.blocks_where(|biome| biome != BiomeId::KEEP);
        let Some(old) = &old.biomes else {
            return set;
        };
        if let (Some(new), Some(old)) = (new.as_uniform(), old.as_uniform())
            && new == old
        {
            return BlockSet::EMPTY;
        }
        let same = set.iter().filter(|&at| new.get(at) == old.get(at));
        let same: BlockSet = same.collect();
        set.subtract(&same);
        set
    }

    /// Where something is to be written: a block, its data or its biome.
    pub fn changes(&self) -> BlockSet {
        let mut set = self.blocks.blocks_where(|state| state != StateId::KEEP);
        for entity in &self.block_entities {
            set.insert(entity.block);
        }
        if let Some(biomes) = &self.biomes {
            set.unite(&biomes.blocks_where(|biome| biome != BiomeId::KEEP));
        }
        set
    }

    /// Leaves the biomes of all blocks but these as they are in the world.
    pub(crate) fn keep_other_biomes(&mut self, these: &BlockSet) {
        if these.is_empty() {
            self.spare_biomes = self.biomes.take().or_else(|| self.spare_biomes.take());
        } else if let Some(biomes) = &mut self.biomes
            && !these.is_full()
        {
            let mut others = these.clone();
            others.invert();
            biomes.fill_set(&others, BiomeId::KEEP);
        }
    }

    /// Leaves these blocks as they are in the world.
    pub(crate) fn leave_out(&mut self, these: &BlockSet) {
        self.blocks.fill_set(these, StateId::KEEP);
        self.block_entities
            .retain(|entity| !these.contains(entity.block));
        if let Some(biomes) = &mut self.biomes {
            biomes.fill_set(these, BiomeId::KEEP);
        }
    }

    /// Turns it into what the world holds after `new` was written over it, apart from fresh data
    /// of blocks that change without any. Answers how many blocks change.
    pub fn lay_over(&mut self, new: &Self) -> u32 {
        let changed = new.blocks.changing(&self.blocks);
        self.blocks
            .fill_from(&changed, &new.blocks, |block| block, Some);
        let replaced = |block| new.block_entities.iter().any(|e| e.block == block);
        self.block_entities
            .retain(|e| !changed.contains(e.block) && !replaced(e.block));
        self.block_entities.extend_from_slice(&new.block_entities);
        if let (Some(old), Some(new)) = (&mut self.biomes, &new.biomes) {
            let set = new.blocks_where(|biome| biome != BiomeId::KEEP);
            old.fill_from(&set, new, |block| block, Some);
        }
        changed.count()
    }

    /// Turns it into [`keep`](Self::keep) without giving memory back.
    pub fn reset(&mut self, y: i32) {
        self.y = y;
        self.blocks.fill(StateId::KEEP);
        self.block_entities.clear();
        if let Some(biomes) = self.biomes.take() {
            self.spare_biomes = Some(biomes);
        }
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
