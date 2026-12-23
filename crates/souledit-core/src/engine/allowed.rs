//! Where an edit may change the world.

use std::fmt::Debug;

use crate::common::biome::BiomeId;
use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::StateId;

/// The positions an edit may change, whatever is there. Asked in the background by several jobs
/// at once, and only about positions that would change.
pub trait Allowed: Debug + Send + Sync {
    /// Takes the positions out of `set` that may not be changed.
    fn retain(&self, at: SectionPos, set: &mut BlockSet);
}

/// Leaves as it is what may not be changed. `changed` are the blocks that differ from `old`;
/// those left out are taken out of it. Answers how many positions are left out.
pub(super) fn leave_out(
    allowed: &dyn Allowed,
    at: SectionPos,
    old: &SectionContent,
    new: &mut SectionContent,
    changed: &mut BlockSet,
) -> u32 {
    let mut left_out = changed.clone();
    left_out.unite(&new.differing_biomes(old));
    if left_out.is_empty() {
        return 0;
    }
    let mut kept = left_out.clone();
    allowed.retain(at, &mut kept);
    left_out.subtract(&kept);
    if left_out.is_empty() {
        return 0;
    }
    changed.subtract(&left_out);
    new.blocks.fill_set(&left_out, StateId::KEEP);
    new.block_entities.retain(|e| !left_out.contains(e.block));
    if let Some(biomes) = &mut new.biomes {
        biomes.fill_set(&left_out, BiomeId::KEEP);
        if biomes.blocks_of(BiomeId::KEEP).is_full() {
            new.spare_biomes = new.biomes.take();
        }
    }
    left_out.count()
}
