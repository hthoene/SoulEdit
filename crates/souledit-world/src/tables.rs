//! The server's blocks with their states, facts and tags, as the core knows them.

use std::sync::Arc;

use souledit_core::common::biome::BiomeTable;
use souledit_core::common::state::{DataVersion, Fact, StateId, StateInfo, StateTableBuilder};
use souledit_core::common::tables::Tables;
use soulkit_server::sdk::abi::data::block_type_flag as flag;
use soulkit_server::sdk::{BlockPos, Color, Error, Key, Result, block_type, raw, registry_entries};
use soulkit_server::sdk::{light_opacities, map_colors, registry_tags, tag_entries};
use soulkit_server::target::by_target;

const BLOCKS: &str = "minecraft:block";
const BIOMES: &str = "minecraft:worldgen/biome";
const AIR: [&str; 3] = ["minecraft:air", "minecraft:cave_air", "minecraft:void_air"];

/// The colours of maps by their number, from 1 on, as the format of map files is publicly described.
/// The native build asks the server for them. The WASM build needs them until its layer has
/// `block_state_facts`; then they can go.
const ON_MAPS: &[u32] = by_target(
    &[],
    &[
        0x7f_b238, 0xf7_e9a3, 0xc7_c7c7, 0xff_0000, 0xa0_a0ff, 0xa7_a7a7, 0x00_7c00, 0xff_ffff,
        0xa4_a8b8, 0x97_6d4d, 0x70_7070, 0x40_40ff, 0x8f_7748, 0xff_fcf5, 0xd8_7f33, 0xb2_4cd8,
        0x66_99d8, 0xe5_e533, 0x7f_cc19, 0xf2_7fa5, 0x4c_4c4c, 0x99_9999, 0x4c_7f99, 0x7f_3fb2,
        0x33_4cb2, 0x66_4c33, 0x66_7f33, 0x99_3333, 0x19_1919, 0xfa_ee4d, 0x5c_dbd5, 0x4a_80ff,
        0x00_d93a, 0x81_5631, 0x70_0200, 0xd1_b1a1, 0x9f_5224, 0x95_576c, 0x70_6c8a, 0xba_8524,
        0x67_7535, 0xa0_4d4e, 0x39_2923, 0x87_6b62, 0x57_5c5c, 0x7a_4958, 0x4c_3e5c, 0x4c_3223,
        0x4c_522a, 0x8e_3c2e, 0x25_1610, 0xbd_3031, 0x94_3f61, 0x5c_191d, 0x16_7e86, 0x3a_8e8c,
        0x56_2c3e, 0x14_b485, 0x64_6464, 0xd8_af93, 0x7f_a796,
    ],
);

/// Asks the server for all names, from `enable` on. Takes some ten milliseconds. The answer holds
/// until data packs are reloaded; then only the tags change, see [`Tagging::again`].
pub fn read_tables() -> Result<Tables> {
    let entity_types = registry_entries("minecraft:entity_type")?;
    let mut tagging = Tagging::new(
        states()?,
        BiomeTable::new(registry_entries(BIOMES)?),
        entity_types.into_iter().map(Into::into).collect(),
    )?;
    while tagging.go_on()? {}
    tagging.finish()
}

/// Tables whose tags are being read, one by one.
#[derive(Debug)]
pub struct Tagging {
    states: StateTableBuilder,
    biomes: BiomeTable,
    entity_types: Arc<[Box<str>]>,
    /// Those still to be read, each with its registry.
    tags: Vec<(&'static str, String)>,
}

impl Tagging {
    /// Reads the tags for the same names and numbers again: the server keeps its blocks, biomes and
    /// kinds of entities until it stops.
    pub fn again(old: &Tables) -> Result<Self> {
        let biomes = BiomeTable::new(old.biomes.names().iter().cloned());
        let entity_types = Arc::clone(&old.entity_types);
        Self::new(old.states.without_tags(), biomes, entity_types)
    }

    fn new(
        states: StateTableBuilder,
        biomes: BiomeTable,
        entity_types: Arc<[Box<str>]>,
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
    let facts_by_state = if by_target(true, false) {
        Some((light_opacities()?, map_colors()?))
    } else {
        None
    };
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
            let (opacity, map_color) = if let Some((opacities, colors)) = &facts_by_state {
                let color = colors.get(at).copied().flatten();
                (opacities.get(at).copied(), color.map(Color::value))
            } else {
                let number = usize::try_from(info.map_color).unwrap_or(0);
                let color = number.checked_sub(1).and_then(|at| ON_MAPS.get(at));
                (None, color.copied())
            };
            Ok(StateInfo {
                text: raw::blocks::state_text(state)?,
                facts,
                map_color,
                light: u8::try_from(info.light_emission).unwrap_or(0),
                opacity,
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
