//! The raw calls of `soulshale.chunks`, all in this file, so that a safe wrapper of the SDK can
//! take their place. Records hold pointers into slices that outlive the call.

use std::ffi::c_void;
use std::ops::RangeInclusive;
use std::ptr;

use souledit_core::common::biome::BiomeId;
use souledit_core::common::light::SectionLight;
use souledit_core::common::pos::{ChunkPos, SECTION_BLOCKS};
use souledit_core::common::section::{Section, SectionContent};
use souledit_core::common::state::StateId;
use soulkit_server::sdk::abi::chunks::{ChunkData, ChunkSection};
use soulkit_server::sdk::abi::{ByteSink, Bytes, ItemsMut, block_state};
use soulkit_server::sdk::{Ctx, Error, Result, WorldHandle, raw, record_size};

/// `batch_flag::REPLACE_BLOCK_ENTITIES`, since 1.5 of the interface; the pinned SDK is older than
/// the oldest supported server.
const REPLACE_BLOCK_ENTITIES: u32 = 4;

/// Memory for the server's form of sections, reused from call to call: 24 KiB per section, and
/// 16 more with biomes.
#[derive(Debug, Default)]
pub struct Buffers {
    palettes: Vec<u32>,
    indices: Vec<u16>,
    biomes: Vec<u32>,
    states: Vec<StateId>,
}

/// Fills blocks and, where there is a buffer for them, biomes of sections of a loaded chunk.
pub fn read(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    chunk: ChunkPos,
    into: &mut [SectionContent],
    buffers: &mut Buffers,
) -> Result<()> {
    let size = into.len() * SECTION_BLOCKS;
    grow(&mut buffers.palettes, size);
    grow(&mut buffers.indices, size);
    if into.iter().any(|section| section.biomes.is_some()) {
        grow(&mut buffers.biomes, size);
    }
    let palettes = buffers
        .palettes
        .as_chunks_mut::<SECTION_BLOCKS>()
        .0
        .iter_mut();
    let indices = buffers
        .indices
        .as_chunks_mut::<SECTION_BLOCKS>()
        .0
        .iter_mut();
    let mut biomes = buffers
        .biomes
        .as_chunks_mut::<SECTION_BLOCKS>()
        .0
        .iter_mut();
    let mut records: Vec<_> = into
        .iter()
        .zip(palettes.zip(indices))
        .map(|(section, (palette, indices))| ChunkSection {
            size: record_size::<ChunkSection>(),
            y: section.y,
            palette: items(palette),
            palette_len: 0,
            indices: items(indices),
            biomes: section
                .biomes
                .as_ref()
                .and_then(|_| biomes.next())
                .map_or_else(none, |biomes| items(biomes)),
        })
        .collect();
    raw::chunks::read(ctx, world, &mut data(chunk, &mut records))?;

    let lengths: Vec<_> = records.iter().map(|r| r.palette_len as usize).collect();
    let palettes = buffers.palettes.as_chunks::<SECTION_BLOCKS>().0.iter();
    let indices = buffers.indices.as_chunks::<SECTION_BLOCKS>().0.iter();
    let mut biomes = buffers.biomes.as_chunks::<SECTION_BLOCKS>().0.iter();
    let content = palettes.zip(lengths).zip(indices);
    for (section, ((palette, length), indices)) in into.iter_mut().zip(content) {
        buffers.states.clear();
        for &state in palette.get(..length).ok_or_else(unexpected)? {
            let state = StateId::new(state).ok_or_else(unexpected)?;
            buffers.states.push(state);
        }
        let loaded = section.blocks.load(&buffers.states, indices);
        loaded.map_err(|e| Error::msg(e.to_string()))?;
        if let Some(into) = &mut section.biomes {
            load_biomes(biomes.next().ok_or_else(unexpected)?, into)?;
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
pub fn read_block_entities(ctx: &Ctx<'_>, world: WorldHandle, chunk: ChunkPos) -> Result<Vec<u8>> {
    #[allow(
        unsafe_code,
        reason = "the server hands block entities over through a C callback"
    )]
    unsafe extern "C" fn append(state: *mut c_void, bytes: Bytes) {
        // SAFETY: `state` is the vector below, which nothing else uses during the call; the
        // server lends the bytes for the time of this callback.
        unsafe { (*state.cast::<Vec<u8>>()).extend_from_slice(bytes.as_slice()) }
    }
    let mut out: Vec<u8> = Vec::new();
    let sink = ByteSink {
        size: record_size::<ByteSink>(),
        state: (&raw mut out).cast(),
        write: append,
    };
    let mut data = data(chunk, &mut []);
    data.block_entities_out = &raw const sink;
    raw::chunks::read(ctx, world, &mut data)?;
    Ok(out)
}

/// Writes sections to a loaded chunk without updates and drops, and answers how many blocks
/// changed.
pub fn write(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    chunk: ChunkPos,
    sections: &[SectionContent],
    block_entities: &[u8],
    buffers: &mut Buffers,
) -> Result<u32> {
    const ZEROS: [u16; SECTION_BLOCKS] = [0; SECTION_BLOCKS];
    let palettes = &mut buffers.palettes;
    palettes.clear();
    for section in sections {
        palettes.extend(section.blocks.palette().iter().map(|&state| match state {
            StateId::KEEP => block_state::NONE,
            state => state.get().into(),
        }));
    }
    let biomes = &mut buffers.biomes;
    biomes.clear();
    for section in sections
        .iter()
        .filter_map(|section| section.biomes.as_ref())
    {
        let number = |biome: BiomeId| match biome {
            BiomeId::KEEP => u32::MAX,
            biome => biome.get().into(),
        };
        match section.indices() {
            Some(indices) => {
                let palette = section.palette();
                biomes.extend(indices.iter().map(|&i| number(palette[usize::from(i)])));
            }
            None => biomes.extend([number(section.palette()[0]); SECTION_BLOCKS]),
        }
    }
    let (mut palettes, mut biomes) = (&palettes[..], biomes.as_chunks::<SECTION_BLOCKS>().0.iter());
    let mut records: Vec<_> = sections
        .iter()
        .map(|section| {
            let (palette, rest) = palettes.split_at(section.blocks.palette().len());
            palettes = rest;
            ChunkSection {
                size: record_size::<ChunkSection>(),
                y: section.y,
                palette: shared(palette),
                palette_len: 0,
                indices: shared(section.blocks.indices().unwrap_or(&ZEROS)),
                biomes: section
                    .biomes
                    .as_ref()
                    .and_then(|_| biomes.next())
                    .map_or_else(none, |biomes| shared(biomes)),
            }
        })
        .collect();
    let mut data = data(chunk, &mut records);
    data.flags = REPLACE_BLOCK_ENTITIES;
    data.block_entities_in = Bytes::new(block_entities);
    raw::chunks::write(ctx, world, &mut data)?;
    Ok(data.changed)
}

fn data(chunk: ChunkPos, sections: &mut [ChunkSection]) -> ChunkData {
    ChunkData {
        size: record_size::<ChunkData>(),
        x: chunk.x,
        z: chunk.z,
        flags: 0,
        sections: items(sections),
        block_entities_out: ptr::null(),
        block_entities_in: Bytes::new(&[]),
        changed: 0,
    }
}

const fn items<T>(items: &mut [T]) -> ItemsMut<T> {
    ItemsMut {
        ptr: items.as_mut_ptr(),
        len: items.len(),
    }
}

/// For a write, which takes the same records as a read but does not change what they point to.
const fn shared<T>(items: &[T]) -> ItemsMut<T> {
    ItemsMut {
        ptr: items.as_ptr().cast_mut(),
        len: items.len(),
    }
}

const fn none<T>() -> ItemsMut<T> {
    items(&mut [])
}

fn grow<T: Clone + Default>(buffer: &mut Vec<T>, size: usize) {
    if buffer.len() < size {
        buffer.resize(size, T::default());
    }
}

fn unexpected() -> Error {
    Error::msg("the server's answer does not fit its description")
}

/// Takes one biome per block. There are only a few different ones, mostly in long rows.
fn load_biomes(biomes: &[u32], into: &mut Section<BiomeId>) -> Result<()> {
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
