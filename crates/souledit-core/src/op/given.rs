//! Blocks that somebody else has computed: a few sections, each with its own content.

use super::{BlockOperation, Reach, empty_replaced, is_sparse};
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, PackedSection, Section, SectionContent};
use crate::common::state::StateId;
use crate::world::OldWorld;

/// Puts these sections into the world. A block that takes data gets fresh ones: a chest is empty
/// afterwards, also where the same one stood.
#[derive(Debug)]
pub struct Given {
    /// Sorted by their places.
    sections: Vec<(SectionPos, PackedSection)>,
    bounds: BlockBox,
}

impl Given {
    /// Sections and the places they go to, each at most once, of which only what lies in `bounds`
    /// counts. Blocks that are [`StateId::KEEP`] stay as they are.
    pub fn new(sections: Vec<(SectionPos, Section)>, bounds: BlockBox) -> Self {
        let packed = sections
            .into_iter()
            .map(|(at, mut section)| (at, PackedSection::pack(&mut section)));
        let mut sections: Vec<_> = packed.collect();
        sections.sort_unstable_by_key(|&(at, _)| (at.x, at.z, at.y));
        Self { sections, bounds }
    }
}

impl BlockOperation for Given {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let mut chunks: Vec<_> = self.sections.iter().map(|(at, _)| at.chunk()).collect();
        chunks.dedup();
        is_sparse(&self.bounds, chunks.len()).then_some(chunks)
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        let place = |(place, _): &(SectionPos, PackedSection)| (place.x, place.z, place.y);
        let found = self
            .sections
            .binary_search_by_key(&(at.x, at.z, at.y), place);
        let Some((_, blocks)) = found.ok().and_then(|found| self.sections.get(found)) else {
            return;
        };
        blocks.unpack(&mut new.blocks);
        let mut outside = BlockSet::from_box(at, &self.bounds);
        outside.invert();
        new.blocks.fill_set(&outside, StateId::KEEP);
        if let Some(old) = old.section(at) {
            empty_replaced(old, new);
        }
    }
}
