//! Chunks in the form of the game, back to the first version whose blocks have names.

use super::chunk::{ChunkError, Names, OldChunk, OldSection, block_entity, section, spread};
use super::chunk::{bits_for, unpack, unpack_dense};
use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::nbt::{Compound, Limits, Tag, read_named};
use crate::common::pos::{ChunkPos, SECTION_BLOCKS};
use crate::common::section::Section;
use crate::common::state::{DataVersion, StateId, StateTable};
use crate::common::tables::Tables;
use crate::upgrade::Upgraders;

/// Since this version (1.18) a chunk has no `Level` around its content, and sections have biomes.
const FLAT: DataVersion = DataVersion(2844);
/// Since this version (1.16) no number of a section lies in two words.
const WHOLE: DataVersion = DataVersion(2529);

/// How far a chunk is made if it is finished; the last ones are of 1.13.
const FINISHED: [&str; 3] = ["full", "fullchunk", "postprocessed"];
/// How far an upgraded chunk was made before, if it had all its blocks: an upgrade calls some
/// finished ones by the step before the last.
const UPGRADED: [&str; 2] = ["full", "spawn"];

/// The number under one of some names.
pub fn int(compound: &Compound, name: &str) -> Option<i32> {
    match compound.get(name)? {
        Tag::Int(number) => Some(*number),
        Tag::Byte(number) => Some((*number).into()),
        _ => None,
    }
}

/// The compounds of a list. Something else there counts as damage.
pub fn compounds(compound: &mut Compound, name: &str) -> Result<Vec<Compound>, ChunkError> {
    let Some(tag) = compound.remove(name) else {
        return Ok(Vec::new());
    };
    let Tag::List(list) = tag else {
        return Err(ChunkError::Damaged);
    };
    let all = list.into_iter().map(|tag| match tag {
        Tag::Compound(compound) => Ok(compound),
        _ => Err(ChunkError::Damaged),
    });
    all.collect()
}

/// Reads NBT that belongs to a region file, and the version that has written it.
pub fn root(bytes: &[u8]) -> Result<(Compound, DataVersion), ChunkError> {
    let limits = Limits::of_bytes(4 * super::MOST_RECORD);
    let (_, root) = read_named(bytes, limits)?;
    // Before 1.9 there was none.
    let version = int(&root, "DataVersion").unwrap_or(0);
    Ok((root, DataVersion(version)))
}

fn is_at(content: &Compound, at: ChunkPos) -> bool {
    [int(content, "xPos"), int(content, "zPos")] == [Some(at.x), Some(at.z)]
}

/// Whether all blocks of a chunk were there. The game sets one that it upgrades back to an earlier
/// step, to make what is new in its version, and notes how far it was.
fn is_finished(content: &Compound) -> bool {
    let is_one_of = |status: Option<&Tag>, all: &[&str]| {
        matches!(status, Some(Tag::String(status))
            if all.contains(&status.strip_prefix("minecraft:").unwrap_or(status)))
    };
    let either = |new, old| content.get(new).or_else(|| content.get(old));
    is_one_of(either("status", "Status"), &FINISHED)
        || matches!(either("retrogen", "below_zero_retrogen"), Some(Tag::Compound(before))
            if is_one_of(before.get("target_status"), &UPGRADED))
}

/// The content of a chunk from before 1.18, which has to be the one at this place.
pub fn level(root: &mut Compound, at: ChunkPos) -> Result<Compound, ChunkError> {
    match root.remove("Level") {
        Some(Tag::Compound(level)) if is_at(&level, at) => Ok(level),
        _ => Err(ChunkError::Damaged),
    }
}

/// Reads a chunk since 1.13 from its NBT.
pub fn read(
    at: ChunkPos,
    (mut root, version): (Compound, DataVersion),
    tables: &Tables,
    upgraders: Option<&Upgraders>,
) -> Result<OldChunk, ChunkError> {
    let mut names = Names::new(version, tables, upgraders)?;
    let is_flat = version >= FLAT;
    if !is_flat {
        root = level(&mut root, at)?;
    } else if !is_at(&root, at) {
        return Err(ChunkError::Damaged);
    }
    if !is_finished(&root) {
        return Err(ChunkError::Missing);
    }

    let mut sections = Vec::new();
    for mut section in compounds(&mut root, if is_flat { "sections" } else { "Sections" })? {
        let y = int(&section, "Y").ok_or(ChunkError::Damaged)?;
        let read = if is_flat {
            flat_section(y, &mut section, &mut names)?
        } else {
            old_section(y, &section, version, &mut names)?
        };
        sections.extend(read);
    }
    let heights = if is_flat {
        let all = sections.iter().map(|section| section.y);
        match (all.clone().min(), all.max()) {
            (Some(low), Some(high)) => low..=high,
            _ => return Err(ChunkError::Damaged),
        }
    } else {
        0..=15
    };

    let block_entities = if is_flat {
        "block_entities"
    } else {
        "TileEntities"
    };
    let block_entities = compounds(&mut root, block_entities)?.into_iter();
    let block_entities = block_entities.filter_map(|data| block_entity(at, data).transpose());
    Ok(OldChunk {
        heights,
        sections,
        block_entities: block_entities.collect::<Result<_, _>>()?,
        upgraded: 0,
        has_biomes: is_flat,
        unknown: names.unknown,
        origin: names.origin,
    })
}

/// The sections of a chunk that this server has upgraded, with the biomes if there is a table for
/// them, and the names in them that nobody knows here.
pub(crate) fn upgraded_blocks(
    bytes: &[u8],
    states: &StateTable,
    biomes: Option<&BiomeTable>,
) -> Result<(Vec<OldSection>, Vec<String>), ChunkError> {
    let (mut root, _) = root(bytes)?;
    let none = BiomeTable::default();
    let mut names = Names::of_now(states, biomes.unwrap_or(&none));
    let mut all = Vec::new();
    for mut section in compounds(&mut root, "sections")? {
        let y = int(&section, "Y").ok_or(ChunkError::Damaged)?;
        if biomes.is_none() {
            section.remove("biomes");
            section.remove("noise_biomes");
        }
        all.extend(flat_section(y, &mut section, &mut names)?);
    }
    Ok((all, names.unknown))
}

/// The text of a state: its name alone, or a compound with its properties.
fn state_text(tag: &Tag) -> Option<String> {
    let entry = match tag {
        Tag::String(name) => return Some(name.clone()),
        Tag::Compound(entry) => entry,
        _ => return None,
    };
    let name = ["Name", "id", ""].iter().find_map(|name| entry.get(name));
    let Some(Tag::String(name)) = name else {
        return None;
    };
    let mut text = name.clone();
    let properties = entry.get("Properties").or_else(|| entry.get("properties"));
    if let Some(Tag::Compound(properties)) = properties {
        let mut before = '[';
        for (name, value) in properties.iter() {
            let Tag::String(value) = value else {
                return None;
            };
            text.push(before);
            text.extend([name, "=", value]);
            before = ',';
        }
        if before == ',' {
            text.push(']');
        }
    }
    Some(text)
}

fn states(palette: &[Tag], names: &mut Names<'_>) -> Result<Vec<StateId>, ChunkError> {
    let states = palette.iter().map(|entry| {
        let text = state_text(entry).ok_or(ChunkError::Damaged)?;
        Ok(names.state(&text))
    });
    states.collect()
}

fn words(tag: Option<&Tag>) -> Result<&[i64], ChunkError> {
    match tag {
        None => Ok(&[]),
        Some(Tag::LongArray(words)) => Ok(words),
        _ => Err(ChunkError::Damaged),
    }
}

/// A section since 1.18; `None` for one that holds only light.
fn flat_section(
    y: i32,
    section_data: &mut Compound,
    names: &mut Names<'_>,
) -> Result<Option<OldSection>, ChunkError> {
    let mut container = |name| match section_data.remove(name) {
        None => Ok(None),
        Some(Tag::Compound(mut container)) => match container.remove("palette") {
            Some(Tag::List(palette)) => Ok(Some((palette, container.remove("data")))),
            _ => Err(ChunkError::Damaged),
        },
        _ => Err(ChunkError::Damaged),
    };
    let Some((palette, data)) = container("block_states")? else {
        return Ok(None);
    };
    // An upgraded chunk has those of the cells, out of which the game makes those of the blocks.
    let biomes = match container("biomes")? {
        None => container("noise_biomes")?,
        biomes => biomes,
    };
    let palette = states(&palette, names)?;
    let mut places = [0; SECTION_BLOCKS];
    if palette.len() > 1 {
        let words = words(data.as_ref())?
            .iter()
            .map(|word| word.cast_unsigned());
        let unpacked = unpack(words, bits_for(palette.len()).max(4), &mut places);
        unpacked.ok_or(ChunkError::Damaged)?;
    }
    let blocks = section(&palette, &places)?;
    let biomes = biomes.map(|(palette, data)| biomes_of(&palette, data.as_ref(), names));
    Ok(Some(OldSection {
        y,
        blocks,
        biomes: biomes.transpose()?,
        unjoined: None,
    }))
}

/// Older versions have a biome for each cell of 4 × 4 × 4 blocks, newer ones one for each block. How
/// long the data is tells which.
fn biomes_of(
    palette: &[Tag],
    data: Option<&Tag>,
    names: &mut Names<'_>,
) -> Result<Section<BiomeId>, ChunkError> {
    let biomes = palette.iter().map(|entry| match entry {
        Tag::String(name) => Ok(names.biome(name)),
        _ => Err(ChunkError::Damaged),
    });
    let biomes = biomes.collect::<Result<Vec<_>, _>>()?;
    let mut places = [0; SECTION_BLOCKS];
    if biomes.len() > 1 {
        let bits = bits_for(biomes.len());
        let words = words(data)?.iter().map(|word| word.cast_unsigned());
        let mut cells = [0; 64];
        if unpack(words.clone(), bits, &mut cells).is_some() {
            places = spread(&cells);
        } else {
            unpack(words, bits, &mut places).ok_or(ChunkError::Damaged)?;
        }
    }
    section(&biomes, &places)
}

/// A section before 1.18; `None` for one that holds only light.
fn old_section(
    y: i32,
    data: &Compound,
    version: DataVersion,
    names: &mut Names<'_>,
) -> Result<Option<OldSection>, ChunkError> {
    let palette = match data.get("Palette") {
        None => return Ok(None),
        Some(Tag::List(palette)) => states(palette, names)?,
        _ => return Err(ChunkError::Damaged),
    };
    let words = words(data.get("BlockStates"))?;
    let bits = bits_for(palette.len()).max(4);
    let mut places = [0; SECTION_BLOCKS];
    let unpacked = if version >= WHOLE {
        let words = words.iter().map(|word| word.cast_unsigned());
        unpack(words, bits, &mut places)
    } else {
        unpack_dense(words, bits, &mut places)
    };
    unpacked.ok_or(ChunkError::Damaged)?;
    Ok(Some(OldSection {
        y,
        blocks: section(&palette, &places)?,
        biomes: None,
        unjoined: None,
    }))
}
