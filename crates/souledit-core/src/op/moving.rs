//! Blocks that go to another place with their data.

use crate::common::nbt::{Compound, EncodedCompound};
use crate::common::pos::BlockIndex;
use crate::common::section::{BlockEntity, BlockSet, SectionContent};
use crate::common::state::StateId;
use crate::entity::LIMITS;

/// Where the data of a block has the items in it.
const ITEMS: [&str; 4] = ["Items", "item", "RecordItem", "Book"];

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

/// Several blocks can have the same source. Of the data that came to `new` after the first `old`
/// only that of blocks for which `is_home` holds stays; what holds items becomes `nothing` elsewhere.
pub(crate) fn keep_data_once(
    old: usize,
    new: &mut SectionContent,
    nothing: StateId,
    is_home: impl Fn(BlockIndex) -> bool,
) {
    if new.block_entities.len() <= old {
        return;
    }
    let blocks = &mut new.blocks;
    let is_only = |entity: &BlockEntity| {
        let is_home = is_home(entity.block);
        if !is_home && holds_items(entity) {
            blocks.set(entity.block, nothing);
        }
        is_home
    };
    let kept: Vec<_> = new.block_entities.drain(old..).filter(is_only).collect();
    new.block_entities.extend(kept);
}

/// Whether there is something in it. What cannot be read could have something.
fn holds_items(entity: &BlockEntity) -> bool {
    let data = entity.data.decode(LIMITS);
    data.map_or(true, |data| {
        ITEMS.iter().any(|name| data.get(name).is_some())
    })
}
