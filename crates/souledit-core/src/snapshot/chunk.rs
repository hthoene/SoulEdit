//! A chunk of a snapshot with the names and numbers of this server.

use std::collections::HashMap;
use std::ops::RangeInclusive;

use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::harmless;
use crate::common::nbt::{Compound, EncodedCompound, NbtError, Tag};
use crate::common::pos::{BlockPos, ChunkPos, SECTION_BLOCKS};
use crate::common::section::{BlockSet, Section};
use crate::common::state::{DataVersion, StateId, StateTable};
use crate::common::tables::Tables;
use crate::upgrade::{Origin, Upgraders};

/// The first version whose blocks have names.
pub const NAMED: DataVersion = DataVersion(1451);

/// A chunk as it was.
#[derive(Debug)]
pub struct OldChunk {
    pub origin: Origin,
    /// The heights of the sections that the world had then. What is missing among them was air.
    pub heights: RangeInclusive<i32>,
    pub sections: Vec<OldSection>,
    /// Data of the version that has written it, until it is upgraded.
    pub block_entities: Vec<(BlockPos, EncodedCompound)>,
    /// How many of them are upgraded.
    pub upgraded: usize,
    /// Whether the biomes are known by name.
    pub has_biomes: bool,
    /// Names that nobody knows here.
    pub unknown: Vec<String>,
}

/// A section of it. What is unknown here is "keep".
#[derive(Debug)]
pub struct OldSection {
    pub y: i32,
    pub blocks: Section,
    pub biomes: Option<Section<BiomeId>>,
    /// Those that join the blocks beside them once they are updated, but do not say how.
    pub unjoined: Option<Box<BlockSet>>,
}

/// Why a chunk is not brought back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChunkError {
    /// It cannot be read.
    Damaged,
    /// The snapshot has its region file with both endings of Soulshale, and only a person can know
    /// which one is right. Soulshale does not use such a region either.
    Doubled,
    /// The snapshot does not have it, or it was not finished then.
    Missing,
    /// Its blocks are numbers, and the list that explains them is missing.
    Unnamed,
    /// An older version has written it, and nobody may upgrade it.
    NotUpgraded,
    /// The plugin may not have it upgraded until an operator allows it.
    Denied,
    /// It is from before Minecraft 1.20, and the server that reads it is set not to upgrade such.
    TooOld,
    /// The server that reads it has too little room on its disk.
    NoSpace,
    /// The world is not loaded any more, so the server does not read it.
    Unloaded,
    /// The backup of the server was deleted meanwhile.
    Gone,
    /// The server has closed the backup meanwhile, and as many others are open as it allows.
    Busy,
    /// The server cannot read or upgrade it, and has said why.
    Refused,
}

impl From<NbtError> for ChunkError {
    fn from(_: NbtError) -> Self {
        Self::Damaged
    }
}

/// What names mean on this server, for one chunk. Each is looked up once.
pub struct Names<'a> {
    pub origin: Origin,
    states: &'a StateTable,
    biomes: &'a BiomeTable,
    known_states: HashMap<String, StateId>,
    known_biomes: HashMap<String, BiomeId>,
    pub unknown: Vec<String>,
}

impl<'a> Names<'a> {
    pub fn new(
        version: DataVersion,
        tables: &'a Tables,
        upgraders: Option<&Upgraders>,
    ) -> Result<Self, ChunkError> {
        if version < NAMED {
            return Err(ChunkError::Damaged);
        }
        let now = tables.states.data_version();
        if version < now && upgraders.is_none() {
            return Err(ChunkError::NotUpgraded);
        }
        Ok(Self {
            origin: Origin::new(version, now, upgraders.map(|upgraders| &upgraders.by)),
            states: &tables.states,
            biomes: &tables.biomes,
            known_states: HashMap::new(),
            known_biomes: HashMap::new(),
            unknown: Vec::new(),
        })
    }

    /// For content of this server's own version.
    pub fn of_now(states: &'a StateTable, biomes: &'a BiomeTable) -> Self {
        let now = states.data_version();
        Self {
            origin: Origin::new(now, now, None),
            states,
            biomes,
            known_states: HashMap::new(),
            known_biomes: HashMap::new(),
            unknown: Vec::new(),
        }
    }

    /// The state a text stands for, "keep" for an unknown one.
    pub fn state(&mut self, text: &str) -> StateId {
        if let Some(&state) = self.known_states.get(text) {
            return state;
        }
        let state = self.origin.state(text, self.states);
        if state.is_none() {
            self.unknown.push(harmless(text));
        }
        let state = state.unwrap_or(StateId::KEEP);
        self.known_states.insert(text.to_owned(), state);
        state
    }

    /// The biome of a name, "keep" for an unknown one.
    pub fn biome(&mut self, name: &str) -> BiomeId {
        if let Some(&biome) = self.known_biomes.get(name) {
            return biome;
        }
        let biome = self.origin.biome(name, self.biomes);
        if biome.is_none() {
            self.unknown.push(harmless(name));
        }
        let biome = biome.unwrap_or(BiomeId::KEEP);
        self.known_biomes.insert(name.to_owned(), biome);
        biome
    }
}

/// How many bits numbers below `count` need.
pub fn bits_for(count: usize) -> u32 {
    count.next_power_of_two().trailing_zeros()
}

/// How many words so many numbers need that lie whole in a word each.
pub const fn words_for(count: usize, bits: u32) -> usize {
    match bits {
        0 => 0,
        _ => count.div_ceil((64 / bits) as usize),
    }
}

/// Unpacks numbers that lie whole in a word each, from its low end up. Answers `None` if there are
/// not as many words as they need.
pub fn unpack(
    words: impl ExactSizeIterator<Item = u64>,
    bits: u32,
    into: &mut [u16],
) -> Option<()> {
    if !(1..=16).contains(&bits) || words.len() != words_for(into.len(), bits) {
        return None;
    }
    let mask = (1 << bits) - 1;
    for (numbers, mut word) in into.chunks_mut((64 / bits) as usize).zip(words) {
        for number in numbers {
            #[allow(clippy::cast_possible_truncation, reason = "at most 16 bits are left")]
            let low = (word & mask) as u16;
            *number = low;
            word >>= bits;
        }
    }
    Some(())
}

/// The same for numbers that lie across the ends of words, as before Minecraft 1.16.
pub fn unpack_dense(words: &[i64], bits: u32, into: &mut [u16]) -> Option<()> {
    if !(1..=16).contains(&bits) || words.len() != (into.len() * bits as usize).div_ceil(64) {
        return None;
    }
    for (number, at) in into.iter_mut().zip((0..).step_by(bits as usize)) {
        let (word, shift) = (at / 64, at % 64);
        let low = words.get(word)?.cast_unsigned() >> shift;
        let high = match words.get(word + 1) {
            Some(next) if shift > 0 => next.cast_unsigned() << (64 - shift),
            _ => 0,
        };
        #[allow(clippy::cast_possible_truncation, reason = "at most 16 bits are left")]
        let low = ((low | high) & ((1 << bits) - 1)) as u16;
        *number = low;
    }
    Some(())
}

/// Makes a section of a palette and the place in it of each block.
pub fn section<T: Copy + Eq>(
    palette: &[T],
    places: &[u16; SECTION_BLOCKS],
) -> Result<Section<T>, ChunkError> {
    let first = *palette.first().ok_or(ChunkError::Damaged)?;
    let mut section = Section::uniform(first);
    let loaded = section.load(palette, places);
    loaded.map_err(|_| ChunkError::Damaged)?;
    Ok(section)
}

/// The places of blocks for those of cells of 4 × 4 × 4 blocks.
pub fn spread(cells: &[u16; 64]) -> [u16; SECTION_BLOCKS] {
    let mut places = [0; SECTION_BLOCKS];
    for (at, place) in places.iter_mut().enumerate() {
        let (x, z, y) = (at & 15, at >> 4 & 15, at >> 8);
        *place = cells[(y >> 2) << 4 | (z >> 2) << 2 | x >> 2];
    }
    places
}

/// The place and the data of a block entity without what the block says itself; `None` if it does
/// not belong to the chunk.
pub fn block_entity(
    at: ChunkPos,
    mut data: Compound,
) -> Result<Option<(BlockPos, EncodedCompound)>, ChunkError> {
    let mut place = [0; 3];
    for (axis, name) in place.iter_mut().zip(["x", "y", "z"]) {
        let Some(Tag::Int(own)) = data.remove(name) else {
            return Ok(None);
        };
        *axis = own;
    }
    data.remove("keepPacked");
    let place = BlockPos::new(place[0], place[1], place[2]);
    if place.section().chunk() != at {
        return Ok(None);
    }
    Ok(Some((place, EncodedCompound::new(&data)?)))
}
