//! The server's blocks with their states, facts and tags, as the core knows them.

use std::sync::Arc;

use souledit_commands::Tables;
use souledit_core::common::biome::BiomeTable;
use souledit_core::common::state::{
    DataVersion, Fact, StateId, StateInfo, StateTable, StateTableBuilder,
};
use soulkit_server::sdk::abi::data::block_type_flag as flag;
use soulkit_server::sdk::{BlockPos, Error, Key, Result, block_type, raw, registry_entries};
use soulkit_server::sdk::{registry_tags, tag_entries};

const BLOCKS: &str = "minecraft:block";
const BIOMES: &str = "minecraft:worldgen/biome";
const AIR: [&str; 3] = ["minecraft:air", "minecraft:cave_air", "minecraft:void_air"];

/// Asks the server for all names. Takes some ten milliseconds; the answer holds until data packs
/// are reloaded.
pub fn read() -> Result<Tables> {
    let entity_types = registry_entries("minecraft:entity_type")?;
    Ok(Tables {
        states: Arc::new(states()?),
        biomes: Arc::new(biomes()?),
        entity_types: entity_types.into_iter().map(Into::into).collect(),
    })
}

fn biomes() -> Result<BiomeTable> {
    let mut table = BiomeTable::new(registry_entries(BIOMES)?);
    for tag in registry_tags(BIOMES)? {
        let entries = tag_entries(BIOMES, &tag)?;
        table = table.with_tag(&tag, entries.iter().map(String::as_str));
    }
    Ok(table)
}

fn states() -> Result<StateTable> {
    let mut version = 0;
    raw::data::game(&mut |game| version = game.data_version)?;
    let mut blocks = Vec::new();
    for name in registry_entries(BLOCKS)? {
        let info = block_type(Key::of(&name)?)?;
        blocks.push((info.first_state, name, info));
    }
    blocks.sort_unstable_by_key(|(first, ..)| *first);

    let mut table = StateTableBuilder::new(DataVersion(version));
    for (first, name, info) in blocks {
        let facts = |flags: u32| {
            let mut facts = Vec::new();
            for (fact, holds) in [
                (Fact::Air, AIR.contains(&name.as_str())),
                (Fact::Solid, flags & flag::SOLID != 0),
                (Fact::Liquid, flags & flag::LIQUID != 0),
                (Fact::BlockEntity, flags & flag::BLOCK_ENTITY != 0),
            ] {
                if holds {
                    facts.push(fact);
                }
            }
            facts
        };
        let states = (first..first + info.state_count).map(|state| {
            let mut facts = facts(info.flags);
            if is_full_cube(state)? {
                facts.push(Fact::FullCube);
            }
            let color = raw::data::block_state_info(state)?.map_color;
            Ok(StateInfo {
                text: raw::blocks::state_text(state)?,
                facts,
                map_color: u8::try_from(color).unwrap_or(0),
            })
        });
        let states = states.collect::<Result<Vec<_>>>()?;
        let number = |state| StateId::new(state).ok_or_else(|| Error::msg("too many block states"));
        let (first, default) = (number(first)?, number(info.default_state)?);
        table
            .add_block(&name, first, default, states)
            .map_err(failed)?;
    }
    for tag in registry_tags(BLOCKS)? {
        let entries = tag_entries(BLOCKS, &tag)?;
        let names = entries.iter().map(String::as_str);
        table.add_tag(&tag, names).map_err(failed)?;
    }
    table.finish().map_err(failed)
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::msg(error.to_string())
}

/// Whether the collision shape is one box over the whole block.
fn is_full_cube(state: u32) -> Result<bool> {
    let (mut boxes, mut full) = (0, false);
    raw::blocks::state_shape(state, BlockPos { x: 0, y: 0, z: 0 }, &mut |shape| {
        boxes += 1;
        let (min, max) = (shape.min, shape.max);
        let low = min.x.max(min.y).max(min.z) <= 0.0;
        full = low && max.x.min(max.y).min(max.z) >= 1.0;
    })?;
    Ok(boxes == 1 && full)
}
