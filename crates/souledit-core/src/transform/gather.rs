//! What a transform sees of the changes before it.

use std::sync::Arc;

use crate::common::biome::BiomeId;
use crate::common::pos::{BlockIndex, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, PackedContent, SectionContent};
use crate::common::state::StateId;
use crate::pattern::gather::{Source, copy_blocks, for_sources, place};

/// The changes of a chunk, section by section from the lowest one up.
pub(crate) type Column = Box<[PackedContent]>;

/// The changes that can land in a chunk, before a transform.
#[derive(Debug)]
pub struct Changes {
    /// The chunks in the order of z and x.
    columns: Vec<(ChunkPos, Arc<Column>)>,
    /// The height of their lowest section.
    first: i32,
}

impl Changes {
    /// The changes of some chunks, in the order of z and x, from the height of a section on.
    pub(crate) const fn new(columns: Vec<(ChunkPos, Arc<Column>)>, first: i32) -> Self {
        Self { columns, first }
    }

    /// The changes of a section, `None` if there are none.
    pub(crate) fn section(&self, at: SectionPos) -> Option<&PackedContent> {
        let chunk = at.chunk();
        let key = |chunk: ChunkPos| (chunk.z, chunk.x);
        let found = self
            .columns
            .binary_search_by_key(&key(chunk), |(at, _)| key(*at));
        let height = usize::try_from(at.y.checked_sub(self.first)?).ok()?;
        let content = self.columns[found.ok()?].1.get(height)?;
        (!content.is_keep()).then_some(content)
    }

    /// All sections with changes.
    pub(crate) fn sections(&self) -> impl Iterator<Item = (SectionPos, &PackedContent)> {
        self.columns.iter().flat_map(move |(chunk, column)| {
            let sections = (self.first..).zip(&**column);
            sections
                .filter(|(_, content)| !content.is_keep())
                .map(|(y, content)| (chunk.section(y), content))
        })
    }
}

/// Fills a section with the changes from the coordinates that `source` answers for an axis and a
/// coordinate on it.
pub(super) fn by_axes(
    at: SectionPos,
    changes: &Changes,
    source: impl Fn(usize, i32) -> i32,
    buffer: &mut SectionContent,
    new: &mut SectionContent,
) {
    let low = at.bounds().min();
    let mut low = [low.x, low.y, low.z].into_iter().enumerate();
    let from = [[0_i32; 16]; 3].map(|mut from| {
        if let Some((axis, low)) = low.next() {
            for (from, own) in from.iter_mut().zip(low..) {
                *from = source(axis, own);
            }
        }
        from
    });
    let sources = Source::straight(from);
    for_sources(&sources, &BlockSet::FULL, |there, part| {
        if let Some(packed) = changes.section(there) {
            packed.unpack_into(buffer);
            carry(buffer, part, |block| place(&sources, block), Some, new);
        }
    });
}

/// Gives each block of `set` the change at the place `from` answers, with the state that `turned` makes of
/// it. Blocks that nothing changes there stay as they are.
pub(super) fn carry(
    changes: &SectionContent,
    set: &BlockSet,
    from: impl Fn(BlockIndex) -> BlockIndex,
    turned: impl Fn(StateId) -> Option<StateId>,
    new: &mut SectionContent,
) {
    let state = |state| (state != StateId::KEEP).then(|| turned(state)).flatten();
    let blocks = (&changes.blocks, &changes.block_entities[..]);
    copy_blocks(blocks, set, &from, state, new);
    if let Some(biomes) = &changes.biomes
        && biomes.as_uniform() != Some(BiomeId::KEEP)
    {
        let known = |biome| (biome != BiomeId::KEEP).then_some(biome);
        new.biomes_mut().fill_from(set, biomes, &from, known);
    }
}
