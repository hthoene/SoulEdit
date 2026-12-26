//! Chunks from before Minecraft 1.13, whose blocks are numbers. The server upgrades their blocks
//! and biomes in the same way as those of files, see [`Stack`]; the data of chests, signs and
//! entities follows one by one, as for every older version.

use std::sync::Arc;

use super::anvil::{compounds, int};
use super::chunk::{ChunkError, OldChunk, OldSection, block_entity};
use crate::common::nbt::{Compound, Tag};
use crate::common::pos::{BlockIndex, ChunkPos, SECTION_BLOCKS};
use crate::common::section::{BlockSet, Section};
use crate::common::state::{DataVersion, StateId};
use crate::common::tables::Tables;
use crate::upgrade::{Around, Numbers, Origin, Refused, Stack, Telling, Upgraders};
use crate::upgrade::{LAST_NUMBERED, fill_pots, is_joining, is_missing, kind, looks_around};

/// The first version whose chunks the server upgrades, that of Minecraft 1.12. The blocks and biomes
/// of older ones are read as those of [`LAST_NUMBERED`].
const OLDEST: DataVersion = DataVersion(1139);
/// These chunks had one biome for each column.
const COLUMNS: usize = 256;
/// The biome of columns whose biome was not known yet.
const NO_BIOME: i8 = -1;

/// The blocks of a chunk, as far as they matter for it and for those beside it.
#[derive(Debug)]
pub struct Blocks {
    /// The sections with blocks, the lowest one first.
    sections: Vec<(usize, Numbers)>,
    /// Kinds that no version had, and where. They count as air there.
    missing: Vec<(usize, BlockIndex, u16)>,
}

impl Blocks {
    /// Those of the content of a chunk.
    pub fn of(level: &mut Compound) -> Result<Self, ChunkError> {
        let mut blocks = Self {
            sections: Vec::new(),
            missing: Vec::new(),
        };
        for section in compounds(level, "Sections")? {
            let y = int(&section, "Y").ok_or(ChunkError::Damaged)?;
            let Some(up) = usize::try_from(y).ok().filter(|up| *up < 16) else {
                continue;
            };
            if blocks.sections.iter().any(|(known, _)| *known == up) {
                return Err(ChunkError::Damaged);
            }
            blocks.take(up, &section)?;
        }
        blocks.sections.sort_unstable_by_key(|(up, _)| *up);
        Ok(blocks)
    }

    fn take(&mut self, up: usize, section: &Compound) -> Result<(), ChunkError> {
        let bytes = |name, count| match section.get(name) {
            Some(Tag::ByteArray(bytes)) if bytes.len() == count => Ok(Some(bytes)),
            None => Ok(None),
            Some(_) => Err(ChunkError::Damaged),
        };
        let kinds = bytes("Blocks", SECTION_BLOCKS)?.ok_or(ChunkError::Damaged)?;
        let data = bytes("Data", SECTION_BLOCKS / 2)?.ok_or(ChunkError::Damaged)?;
        let high = bytes("Add", SECTION_BLOCKS / 2)?;
        let half = |halves: &[i8], at: usize| {
            u16::from(halves[at / 2].cast_unsigned() >> (at % 2 * 4) & 15)
        };
        let mut numbers: Numbers = Box::new([0; SECTION_BLOCKS]);
        for (block, into) in BlockIndex::all().zip(&mut *numbers) {
            let at = block.get();
            let high = high.map_or(0, |high| half(high, at));
            let whole = high << 8 | u16::from(kinds[at].cast_unsigned());
            if is_missing(whole) {
                self.missing.push((up, block, whole));
            } else {
                *into = whole << 4 | half(data, at);
            }
        }
        if numbers.iter().any(|&number| kind(number) != 0) {
            self.sections.push((up, numbers));
        }
        Ok(())
    }

    fn numbers(&self, up: usize) -> Option<&Numbers> {
        let own = self.sections.iter().find(|(own, _)| *own == up);
        own.map(|(_, numbers)| numbers)
    }
}

/// What a chunk needs besides its own content.
pub struct Needs<'a> {
    pub tables: &'a Tables,
    pub upgraders: Option<&'a Upgraders>,
    /// The dimension it was in.
    pub dimension: &'static str,
    /// Whether anybody wants its biomes.
    pub biomes: bool,
    /// The blocks of the chunks beside it, if the snapshot has them.
    pub beside: &'a dyn Fn(ChunkPos) -> Option<Arc<Blocks>>,
}

/// Reads the content of a chunk. The second answer is what the server says if it refuses it.
pub fn read(
    at: ChunkPos,
    version: DataVersion,
    level: &mut Compound,
    needs: &Needs<'_>,
) -> Result<OldChunk, (ChunkError, Option<String>)> {
    let plain = |error| (error, None);
    let upgraders = needs.upgraders.ok_or(plain(ChunkError::NotUpgraded))?;
    if int(level, "TerrainPopulated").unwrap_or(0) == 0 {
        return Err(plain(ChunkError::Missing));
    }
    let blocks = Blocks::of(level).map_err(plain)?;
    let entities = compounds(level, "TileEntities").map_err(plain)?;
    let entities = entities.into_iter();
    let entities = entities.filter_map(|data| block_entity(at, data).transpose());
    let block_entities: Vec<_> = entities.collect::<Result<_, _>>().map_err(plain)?;

    let mut telling = Vec::new();
    for (place, data) in &block_entities {
        let up = usize::try_from(place.section().y).ok();
        let numbers = up.and_then(|up| blocks.numbers(up));
        let own = numbers.map_or(0, |numbers| kind(numbers[place.index().get()]));
        if let Some(of_block) = Telling::of(own) {
            let data = data.decode(crate::entity::LIMITS);
            let data = data.map_err(|error| plain(error.into()))?;
            telling.push(of_block.part(*place, &data));
        }
    }
    fill_pots(&blocks.sections, &mut telling);
    let biomes = match level.remove("Biomes").filter(|_| needs.biomes) {
        Some(Tag::ByteArray(biomes)) if biomes.len() == COLUMNS && !biomes.contains(&NO_BIOME) => {
            Some(Tag::ByteArray(biomes))
        }
        _ => None,
    };
    let now = needs.tables.states.data_version();
    let origin = Origin::new(version, now, Some(&upgraders.by));
    let has_biomes = biomes.is_some();
    let stack = Stack {
        foot: at.section(0),
        around: around(at, &blocks, needs.beside),
        entities: telling,
        biomes: biomes.map(|biomes| (biomes, Arc::clone(&needs.tables.biomes))),
        dimension: needs.dimension,
        is_converted: int(level, "convertedFromAlphaFormat").is_some_and(|flag| flag != 0),
        states: Arc::clone(&needs.tables.states),
        sections: blocks.sections,
    };
    let named = if version < OLDEST {
        upgraders.stack(&origin.with_version(LAST_NUMBERED), &stack)
    } else {
        upgraders.stack(&origin, &stack)
    };
    let named = named.map_err(|why| match why {
        Refused::Denied => plain(ChunkError::Denied),
        Refused::TooLarge => (
            ChunkError::Refused,
            Some("it takes too much memory to upgrade".to_owned()),
        ),
        Refused::Other(why) => (ChunkError::Refused, Some(why)),
    })?;

    let air = needs.tables.states.parse("air").unwrap_or(StateId::KEEP);
    let mut sections: Vec<_> = (0..16)
        .map(|y| OldSection {
            y,
            blocks: Section::uniform(air),
            biomes: None,
            unjoined: None,
        })
        .collect();
    for (up, states) in named.sections {
        sections[up].blocks = states;
    }
    for (up, biomes) in named.biomes {
        sections[up].biomes = Some(biomes);
    }
    for (up, numbers) in &stack.sections {
        let joining = BlockSet::from_indices(numbers, |number| is_joining(kind(number)));
        sections[*up].unjoined = (!joining.is_empty()).then(|| Box::new(joining));
    }
    let mut unknown = named.unknown;
    let mut kinds = Vec::new();
    for (up, block, kind) in blocks.missing {
        sections[up].blocks.set(block, StateId::KEEP);
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    unknown.extend(kinds.iter().map(u16::to_string));
    Ok(OldChunk {
        origin,
        heights: 0..=15,
        sections,
        block_entities,
        upgraded: 0,
        has_biomes,
        unknown,
    })
}

/// Whether an operator has yet to allow that such chunks are upgraded. Asks with an empty one.
pub fn is_denied(tables: &Tables, upgraders: &Upgraders) -> bool {
    let stack = Stack {
        foot: ChunkPos::new(0, 0).section(0),
        sections: Vec::new(),
        entities: Vec::new(),
        biomes: None,
        dimension: "minecraft:overworld",
        is_converted: false,
        around: None,
        states: Arc::clone(&tables.states),
    };
    let now = tables.states.data_version();
    let origin = Origin::new(LAST_NUMBERED, now, Some(&upgraders.by));
    matches!(upgraders.stack(&origin, &stack), Err(Refused::Denied))
}

/// The logs, leaves and chests in and around a chunk; `None` if nothing in it depends on them.
fn around(
    at: ChunkPos,
    blocks: &Blocks,
    beside: &dyn Fn(ChunkPos) -> Option<Arc<Blocks>>,
) -> Option<Around> {
    let mut numbers = blocks.sections.iter().flat_map(|(_, numbers)| &**numbers);
    if !numbers.any(|&number| looks_around(kind(number))) {
        return None;
    }
    let mut around = Around::new(&blocks.sections);
    for side in Around::sides() {
        let [x, z] = side;
        let Some(other) = beside(ChunkPos::new(at.x + x, at.z + z)) else {
            continue;
        };
        for up in around.heights() {
            if let Some(numbers) = other.numbers(up) {
                around.put(side, up, numbers);
            }
        }
    }
    Some(around)
}
