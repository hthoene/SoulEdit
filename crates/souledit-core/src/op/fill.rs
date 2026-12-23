//! Filling a shape: `//set`, `//replace` and every command that differs from them only in shape
//! or mask.

use std::sync::Arc;

use super::{BlockOperation, Reach, is_sparse};
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::mask::Mask;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// Puts a pattern on the blocks of a shape that match a mask.
#[derive(Debug)]
pub struct Fill {
    /// Where.
    pub shape: Arc<dyn Shape>,
    /// Which blocks there; all without one.
    pub mask: Option<Box<dyn Mask>>,
    /// With what.
    pub pattern: Box<dyn Pattern>,
    /// That of the context the mask and the pattern were read with; tells whether a formula in
    /// them has failed.
    pub shared: Arc<Shared>,
}

impl BlockOperation for Fill {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let chunks = self.shape.chunks()?;
        is_sparse(&self.shape.bounds(), chunks.len()).then_some(chunks)
    }

    fn reach(&self) -> Reach {
        let pattern = self.pattern.reach();
        self.mask
            .as_ref()
            .map_or(pattern, |mask| mask.reach().and(pattern))
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        self.fill(at, old, self.shape.blocks_in(at), new);
    }

    fn has_parts(&self) -> bool {
        // Formulas that share a memory have to run in the same order as without parts, first
        // those of the mask for the whole section.
        self.shared.has_formulas() && !self.reach().in_order
    }

    fn compute_part(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        part: &BlockSet,
        new: &mut SectionContent,
    ) {
        let mut set = self.shape.blocks_in(at);
        set.intersect(part);
        self.fill(at, old, set, new);
    }
}

impl Fill {
    /// Fills only those blocks of the shape in a section that are in `set`.
    pub(crate) fn fill(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        mut set: BlockSet,
        new: &mut SectionContent,
    ) {
        if set.is_empty() {
            return;
        }
        if let Some(mask) = &self.mask {
            mask.retain(at, old, &mut set);
            if set.is_empty() {
                return;
            }
        }
        self.pattern.fill(at, old, &set, new);
    }
}
