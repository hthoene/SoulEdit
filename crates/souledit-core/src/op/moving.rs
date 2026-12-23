//! Blocks that go to another place with their data.

use crate::common::nbt::{Compound, EncodedCompound};
use crate::common::pos::BlockIndex;
use crate::common::section::{BlockEntity, BlockSet, SectionContent};

/// Puts a block of an old section into a new one, with its data.
pub(super) fn copy_block(
    (old, from): (&SectionContent, BlockIndex),
    to: BlockIndex,
    new: &mut SectionContent,
) {
    new.blocks.set(to, old.blocks.get(from));
    let mut entities = old.block_entities.iter();
    if let Some(entity) = entities.find(|entity| entity.block == from) {
        new.block_entities.push(BlockEntity {
            block: to,
            data: entity.data.clone(),
        });
    }
}

/// Gives fresh data to blocks that are replaced by one of the same state without data. Writing the
/// state alone would change nothing, and what lay in a chest would be there twice.
pub(crate) fn empty_replaced(old: &SectionContent, new: &mut SectionContent) {
    if old.block_entities.is_empty() {
        return;
    }
    let with_data: BlockSet = new.block_entities.iter().map(|e| e.block).collect();
    for &BlockEntity { block, .. } in &old.block_entities {
        let state = new.blocks.get(block);
        if state == old.blocks.get(block)
            && !with_data.contains(block)
            && let Ok(data) = EncodedCompound::new(&Compound::new())
        {
            new.block_entities.push(BlockEntity { block, data });
        }
    }
}
