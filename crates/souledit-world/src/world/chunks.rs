//! Whole sections between the server's form and ours.

use std::ops::RangeInclusive;

use souledit_core::common::biome::BiomeId;
use souledit_core::common::light::SectionLight;
use souledit_core::common::pos::{ChunkPos, SECTION_BLOCKS};
use souledit_core::common::section::{BlockSet, Section, SectionContent};
use souledit_core::common::state::StateId;
use souledit_core::world::UpdateKind;
use soulkit_server::sdk::chunk::{
    BiomeDetail, Biomes, BlockUpdates, ChunkRead, ChunkSections, ChunkWrite, KEEP_BIOME,
    SectionMask,
};
use soulkit_server::sdk::{BlockState, Ctx, Error, Result, WorldHandle, raw};

/// Memory for the server's form of sections, reused from call to call: 24 KiB per section, and
/// 16 more with biomes.
#[derive(Debug, Default)]
pub struct Buffers {
    sections: ChunkSections,
    /// The palette of a section, in the server's form or ours.
    server_states: Vec<BlockState>,
    states: Vec<StateId>,
}

impl Buffers {
    /// The block entities that were read last, as binary NBT.
    pub(super) fn block_entities(&self) -> &[u8] {
        self.sections.block_entities_nbt()
    }
}

/// Fills blocks and, where there is a buffer for them, biomes of sections of a loaded chunk.
pub fn read(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    chunk: ChunkPos,
    into: &mut [SectionContent],
    buffers: &mut Buffers,
) -> Result<()> {
    let ctx = ctx.world(world);
    read_from(into, ChunkRead::new(), buffers, |heights, what, found| {
        ctx.read_chunk(chunk.x, chunk.z, heights, what, found)
    })
}

/// The same from whatever reads chunks: `read` gets the heights, what to read and where to.
pub(super) fn read_from(
    into: &mut [SectionContent],
    what: ChunkRead,
    buffers: &mut Buffers,
    read: impl FnOnce(Vec<i32>, ChunkRead, &mut ChunkSections) -> Result<()>,
) -> Result<()> {
    let with_biomes = into.iter().any(|section| section.biomes.is_some());
    let what = what.biomes(if with_biomes {
        BiomeDetail::Blocks
    } else {
        BiomeDetail::Skip
    });
    let heights = into.iter().map(|section| section.y).collect();
    read(heights, what, &mut buffers.sections)?;
    for (section, found) in into.iter_mut().zip(&buffers.sections) {
        buffers.states.clear();
        for state in found.palette() {
            let state = StateId::new(state.0).ok_or_else(unexpected)?;
            buffers.states.push(state);
        }
        let indices = found.indices().ok_or_else(unexpected)?;
        let loaded = section.blocks.load(&buffers.states, indices);
        loaded.map_err(|e| Error::msg(e.to_string()))?;
        if let Some(into) = &mut section.biomes {
            let Some(Biomes::Blocks(biomes)) = found.biomes() else {
                return Err(unexpected());
            };
            load_biomes(biomes, into)?;
        }
    }
    Ok(())
}

/// The light in sections of a loaded chunk; `all` are those of the world.
pub fn read_light(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    chunk: ChunkPos,
    (all, heights): (&RangeInclusive<i32>, RangeInclusive<i32>),
) -> Result<Vec<SectionLight>> {
    let bytes = raw::chunks::light(ctx, world, chunk.x, chunk.z)?;
    // First the light of the sky in all sections from the lowest up, then that of the blocks.
    let levels = bytes.as_chunks::<{ SECTION_BLOCKS / 2 }>().0;
    let (sky, block) = levels.split_at(levels.len() / 2);
    let section = |y: i32| {
        let place = usize::try_from(y - all.start()).ok()?;
        Some(SectionLight {
            sky: *sky.get(place)?,
            block: *block.get(place)?,
        })
    };
    let sections: Option<_> = heights.map(section).collect();
    sections.ok_or_else(unexpected)
}

/// The block entities of a loaded chunk as binary NBT.
pub fn read_block_entities<'b>(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    chunk: ChunkPos,
    buffers: &'b mut Buffers,
) -> Result<&'b [u8]> {
    let what = ChunkRead::new().block_entities();
    let found = &mut buffers.sections;
    ctx.world(world)
        .read_chunk(chunk.x, chunk.z, [], what, found)?;
    Ok(found.block_entities_nbt())
}

/// Writes sections to a loaded chunk without updates and drops, and answers how many blocks
/// changed. On an error nothing is written: data of block entities that takes the place of the old
/// one is checked before the first block changes.
pub fn write(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    chunk: ChunkPos,
    sections: &[SectionContent],
    block_entities: &[u8],
    buffers: &mut Buffers,
) -> Result<u32> {
    let server_state = |state| match state {
        StateId::KEEP => BlockState::NONE,
        state => BlockState(state.get().into()),
    };
    let all = &mut buffers.sections;
    all.clear();
    for section in sections {
        let into = all.section(section.y);
        match (section.blocks.palette(), section.blocks.indices()) {
            (palette, Some(indices)) => {
                buffers.server_states.clear();
                let states = palette.iter().map(|&state| server_state(state));
                buffers.server_states.extend(states);
                into.set_blocks(&buffers.server_states, indices)?;
            }
            (palette, None) => into.fill(server_state(palette[0])),
        }
        if let Some(biomes) = &section.biomes {
            into.set_biomes(Biomes::Blocks(&server_biomes(biomes)));
        }
    }
    all.set_block_entities_nbt(block_entities);
    let how = ChunkWrite::new().replace_block_entities();
    ctx.world(world).write_chunk(chunk.x, chunk.z, all, how)
}

/// Runs the server's updates for blocks of a loaded chunk that are already there.
pub fn update(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    chunk: ChunkPos,
    blocks: &[(i32, BlockSet)],
    kind: UpdateKind,
) -> Result<()> {
    let masks = blocks.iter().map(|(y, set)| {
        let mut mask = SectionMask::new(*y);
        *mask.words_mut() = *set.words();
        mask
    });
    let masks: Vec<_> = masks.collect();
    let updates = match kind {
        UpdateKind::Shapes => BlockUpdates::Shapes,
        UpdateKind::ShapesWithoutDrops => BlockUpdates::ShapesWithoutDrops,
        UpdateKind::Neighbors => BlockUpdates::Neighbors,
    };
    let world = ctx.world(world);
    world.update_blocks(chunk.x, chunk.z, &masks, updates)?;
    Ok(())
}

fn server_biomes(biomes: &Section<BiomeId>) -> [u32; SECTION_BLOCKS] {
    let number = |biome| match biome {
        BiomeId::KEEP => KEEP_BIOME,
        biome => biome.get().into(),
    };
    let palette = biomes.palette();
    match biomes.indices() {
        Some(indices) => indices.map(|index| number(palette[usize::from(index)])),
        None => [number(palette[0]); SECTION_BLOCKS],
    }
}

fn unexpected() -> Error {
    Error::msg("the server's answer does not fit its description")
}

/// Takes one biome per block. There are only a few different ones, mostly in long rows.
fn load_biomes(biomes: &[u32; SECTION_BLOCKS], into: &mut Section<BiomeId>) -> Result<()> {
    let mut palette = Vec::new();
    let mut indices = [0; SECTION_BLOCKS];
    let mut last = 0;
    for (index, &biome) in indices.iter_mut().zip(biomes) {
        let biome = BiomeId::new(biome).ok_or_else(unexpected)?;
        if palette.get(usize::from(last)) != Some(&biome) {
            let known = palette.iter().position(|&known| known == biome);
            let place = known.unwrap_or_else(|| {
                palette.push(biome);
                palette.len() - 1
            });
            last = u16::try_from(place).map_err(|_| unexpected())?;
        }
        *index = last;
    }
    into.load(&palette, &indices)
        .map_err(|e| Error::msg(e.to_string()))
}
