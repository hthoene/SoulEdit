//! The server's blocks with their states, facts and tags, as the core knows them.

use std::sync::Arc;

use souledit_core::common::biome::BiomeTable;
use souledit_core::common::state::{DataVersion, Fact, StateId, StateInfo, StateTableBuilder};
use souledit_core::common::tables::{Placeable, Tables};
use soulkit_server::sdk::abi::data::block_type_flag as flag;
use soulkit_server::sdk::{BlockPos, Color, Error, Key, Result, block_type, raw, registry_entries};
use soulkit_server::sdk::{light_opacities, map_colors, registry_tags, tag_entries};

const BLOCKS: &str = "minecraft:block";
const BIOMES: &str = "minecraft:worldgen/biome";
const FEATURES: &str = "minecraft:worldgen/feature";
const STRUCTURES: &str = "minecraft:worldgen/structure";
const AIR: [&str; 3] = ["minecraft:air", "minecraft:cave_air", "minecraft:void_air"];

/// Asks the server for all names, from `enable` on. Takes some ten milliseconds. The answer holds
/// until data packs are reloaded; then only the tags change, see [`Tagging::again`].
pub fn read_tables() -> Result<Tables> {
    let entity_types = registry_entries("minecraft:entity_type")?;
    let mut tagging = Tagging::new(
        states()?,
        BiomeTable::new(registry_entries(BIOMES)?),
        boxed(entity_types).into(),
        Arc::new(Placeable {
            features: boxed(registry_entries(FEATURES).unwrap_or_default()),
            structures: boxed(registry_entries(STRUCTURES).unwrap_or_default()),
        }),
    )?;
    while tagging.go_on()? {}
    tagging.finish()
}

fn boxed(ids: Vec<String>) -> Vec<Box<str>> {
    ids.into_iter().map(Into::into).collect()
}

/// Tables whose tags are being read, one by one.
#[derive(Debug)]
pub struct Tagging {
    states: StateTableBuilder,
    biomes: BiomeTable,
    entity_types: Arc<[Box<str>]>,
    placeable: Arc<Placeable>,
    /// Those still to be read, each with its registry.
    tags: Vec<(&'static str, String)>,
}

impl Tagging {
    /// Reads the tags for the same names and numbers again: the server keeps its blocks, biomes and
    /// kinds of entities until it stops.
    pub fn again(old: &Tables) -> Result<Self> {
        let biomes = BiomeTable::new(old.biomes.names().iter().cloned());
        let entity_types = Arc::clone(&old.entity_types);
        let placeable = Arc::clone(&old.placeable);
        Self::new(old.states.without_tags(), biomes, entity_types, placeable)
    }

    fn new(
        states: StateTableBuilder,
        biomes: BiomeTable,
        entity_types: Arc<[Box<str>]>,
        placeable: Arc<Placeable>,
    ) -> Result<Self> {
        let mut tags = Vec::new();
        for registry in [BLOCKS, BIOMES] {
            let names = registry_tags(registry)?;
            tags.extend(names.into_iter().map(|name| (registry, name)));
        }
        Ok(Self {
            states,
            biomes,
            entity_types,
            placeable,
            tags,
        })
    }

    /// Reads the next tag; `false` if there is none.
    pub fn go_on(&mut self) -> Result<bool> {
        let Some((registry, tag)) = self.tags.pop() else {
            return Ok(false);
        };
        let entries = tag_entries(registry, &tag)?;
        let names = entries.iter().map(String::as_str);
        if registry == BLOCKS {
            self.states.add_tag(&tag, names).map_err(failed)?;
        } else {
            self.biomes = std::mem::take(&mut self.biomes).with_tag(&tag, names);
        }
        Ok(true)
    }

    /// The tables with the tags read so far.
    pub fn finish(self) -> Result<Tables> {
        Ok(Tables {
            states: Arc::new(self.states.finish().map_err(failed)?),
            biomes: Arc::new(self.biomes),
            entity_types: self.entity_types,
            placeable: self.placeable,
        })
    }
}

fn states() -> Result<StateTableBuilder> {
    let mut version = 0;
    raw::data::game(&mut |game| version = game.data_version)?;
    let mut blocks = Vec::new();
    for name in registry_entries(BLOCKS)? {
        let info = block_type(Key::of(&name)?)?;
        blocks.push((info.first_state, name, info));
    }
    blocks.sort_unstable_by_key(|(first, ..)| *first);

    let mut table = StateTableBuilder::new(DataVersion(version));
    // Both for all states at once.
    let (opacities, colors) = (light_opacities()?, map_colors()?);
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
            let info = raw::data::block_state_info(state)?;
            let at = usize::try_from(state).unwrap_or(usize::MAX);
            Ok(StateInfo {
                text: raw::blocks::state_text(state)?,
                facts,
                map_color: colors.get(at).copied().flatten().map(Color::value),
                light: u8::try_from(info.light_emission).unwrap_or(0),
                opacity: opacities.get(at).copied().unwrap_or(0),
            })
        });
        let states = states.collect::<Result<Vec<_>>>()?;
        let number = |state| StateId::new(state).ok_or_else(|| Error::msg("too many block states"));
        let (first, default) = (number(first)?, number(info.default_state)?);
        table
            .add_block(&name, first, default, states)
            .map_err(failed)?;
    }
    Ok(table)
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
