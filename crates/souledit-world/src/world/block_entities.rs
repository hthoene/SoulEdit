//! Block entities between the server's form, one list per chunk with positions in the world, and
//! ours, by section and block.

use souledit_core::common::nbt::{
    Compound, EncodedCompound, Limits, NbtError, Tag, parse, read_named,
};
use souledit_core::common::pos::{BlockPos, ChunkPos};
use souledit_core::common::section::{BlockEntity, SectionContent};
use soulkit_server::sdk::warn;
use soulkit_server::trouble;

/// The name of the list.
const LIST: &str = "block_entities";
/// More than a chunk full of full containers takes. The data comes from the server itself.
pub(super) const LIMITS: Limits = Limits::of_bytes(1 << 30);

/// Puts the block entities of a chunk into the sections they belong to; others are left out.
pub fn split(data: &[u8], sections: &mut [SectionContent]) -> Result<(), NbtError> {
    let (_, mut root) = read_named(data, LIMITS)?;
    let Some(Tag::List(entities)) = root.remove(LIST) else {
        return Ok(());
    };
    for entity in entities {
        let Tag::Compound(mut data) = entity else {
            continue;
        };
        let Some(pos) = take_position(&mut data) else {
            trouble::note("reading a block entity", &"no position");
            warn!("a block entity without a position is left out: {data:?}");
            continue;
        };
        let y = pos.section().y;
        if let Some(section) = sections.iter_mut().find(|section| section.y == y) {
            section.block_entities.push(BlockEntity {
                block: pos.index(),
                data: EncodedCompound::new(&data)?,
            });
        }
    }
    Ok(())
}

/// The data of a single block entity from its text in the server's form.
pub fn data_of(text: &str) -> Option<EncodedCompound> {
    let Ok(Tag::Compound(mut data)) = parse(text, LIMITS) else {
        trouble::note("reading a block entity", &"no data");
        warn!("the data of a block entity cannot be read: {text}");
        return None;
    };
    take_position(&mut data)?;
    EncodedCompound::new(&data).ok()
}

/// How many block entities there are in the server's form.
pub fn count(data: &[u8]) -> Result<usize, NbtError> {
    let (_, root) = read_named(data, LIMITS)?;
    Ok(match root.get(LIST) {
        Some(Tag::List(entities)) => entities.len(),
        _ => 0,
    })
}

pub(super) fn take_position(data: &mut Compound) -> Option<BlockPos> {
    let mut number = |name| match data.remove(name) {
        Some(Tag::Int(number)) => Some(number),
        _ => None,
    };
    let (x, y, z) = (number("x"), number("y"), number("z"));
    Some(BlockPos::new(x?, y?, z?))
}

/// The block entities of all sections in the server's form; nothing if there are none.
pub fn join(chunk: ChunkPos, sections: &[SectionContent]) -> Vec<u8> {
    let count: usize = sections.iter().map(|s| s.block_entities.len()).sum();
    if count == 0 {
        return Vec::new();
    }
    let mut data = Vec::new();
    // A compound without a name, in it a list of compounds.
    data.extend([10, 0, 0, 9]);
    put_name(&mut data, LIST);
    data.push(10);
    // At most one per block of a chunk.
    data.extend(u32::try_from(count).unwrap_or(0).to_be_bytes());
    for section in sections {
        for entity in &section.block_entities {
            let pos = chunk.section(section.y).block(entity.block);
            for (name, number) in [("x", pos.x), ("y", pos.y), ("z", pos.z)] {
                data.push(3);
                put_name(&mut data, name);
                data.extend(number.to_be_bytes());
            }
            // The other entries with the mark that ends the compound.
            data.extend(entity.data.as_bytes());
        }
    }
    data.push(0);
    data
}

/// Only for short names.
pub(super) fn put_name(data: &mut Vec<u8>, name: &str) {
    data.extend(u16::try_from(name.len()).unwrap_or(0).to_be_bytes());
    data.extend(name.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use souledit_core::common::pos::BlockIndex;

    #[test]
    fn joined_block_entities_split_into_the_same_ones() {
        let entity = |block, items| {
            let mut data = Compound::new();
            data.insert("id", Tag::String("minecraft:chest".to_owned()));
            data.insert("Items", Tag::IntArray(vec![items; 3]));
            BlockEntity {
                block,
                data: EncodedCompound::new(&data).unwrap(),
            }
        };
        let mut sections = [-2, 5].map(SectionContent::keep);
        sections[0].block_entities = vec![
            entity(BlockIndex::at(0, 0, 0), 1),
            entity(BlockIndex::at(15, 3, 9), 2),
        ];
        sections[1].block_entities = vec![entity(BlockIndex::at(1, 15, 2), 3)];
        let data = join(ChunkPos::new(-7, 3), &sections);
        let mut read = [5, -2].map(SectionContent::keep);
        split(&data, &mut read).unwrap();
        assert_eq!(read[0].block_entities, sections[1].block_entities);
        assert_eq!(read[1].block_entities, sections[0].block_entities);
        assert_eq!(join(ChunkPos::new(0, 0), &read[..0]), [0_u8; 0]);
    }
}
