//! Chunks in the form of Soulshale: numbers instead of names, which lists beside them explain.
//!
//! All numbers are little-endian except the words of a section. A chunk begins with the version of
//! the form, how far it is made, its flags and the version of the game's data.

use super::chunk::{ChunkError, Names, OldChunk, OldSection, block_entity, section, spread};
use super::chunk::{unpack, words_for};
use crate::common::biome::BiomeId;
use crate::common::bytes::Bytes;
use crate::common::nbt::{EncodedCompound, Limits};
use crate::common::pos::{BlockPos, ChunkPos, SECTION_BLOCKS};
use crate::common::section::Section;
use crate::common::state::{DataVersion, StateId};
use crate::common::tables::Tables;
use crate::upgrade::Upgraders;

/// The versions of the form that are known.
const KNOWN: std::ops::RangeInclusive<u8> = 1..=3;
/// Chunks that are finished have this mark.
const FULL: u8 = 9;
/// The game's worlds have far fewer sections above each other.
const MOST_SECTIONS: usize = 256;

/// What the numbers of the states in the chunks of a version mean.
#[derive(Debug)]
pub struct StateNames(Vec<Box<str>>);

impl StateNames {
    /// Reads a list: the part `[block_states]` has a line for each state in the order of the
    /// numbers.
    pub fn parse(text: &str) -> Self {
        let lines = text.lines().map(str::trim);
        let mut lines = lines.skip_while(|line| *line != "[block_states]");
        lines.next();
        let names = lines.take_while(|line| !line.starts_with('['));
        let names = names.filter(|line| !line.is_empty());
        Self(names.map(Box::from).collect())
    }

    /// Whether it names nothing.
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The version of the game's data that has written a chunk.
pub fn version_of(bytes: &[u8]) -> Result<DataVersion, ChunkError> {
    let version = bytes.get(3..).and_then(<[u8]>::first_chunk);
    let version = version.copied().map(i32::from_le_bytes);
    version.map(DataVersion).ok_or(ChunkError::Damaged)
}

/// Reads a chunk. Without `names` its numbers are those of this server.
pub fn read(
    at: ChunkPos,
    bytes: &[u8],
    names: Option<&StateNames>,
    tables: &Tables,
    upgraders: Option<&Upgraders>,
) -> Result<OldChunk, ChunkError> {
    let version = version_of(bytes)?;
    let mut source = Bytes(bytes);
    let head = source.array::<7>().ok_or(ChunkError::Damaged)?;
    let [form, status, flags, ..] = head;
    if !KNOWN.contains(&form) {
        return Err(ChunkError::Damaged);
    }
    if status != FULL {
        return Err(ChunkError::Missing);
    }
    let known = Names::new(version, tables, upgraders)?;
    let reader = Reader {
        source,
        form,
        tables,
        state_names: names,
        names: known,
        biomes: Vec::new(),
    };
    reader.chunk(at, flags).ok_or(ChunkError::Damaged)?
}

struct Reader<'a> {
    source: Bytes<'a>,
    form: u8,
    tables: &'a Tables,
    state_names: Option<&'a StateNames>,
    names: Names<'a>,
    /// The numbers of the biomes in this chunk and what they mean.
    biomes: Vec<(u16, BiomeId)>,
}

impl Reader<'_> {
    /// `None` if it ends too early or a number makes no sense.
    fn chunk(mut self, at: ChunkPos, flags: u8) -> Option<Result<OldChunk, ChunkError>> {
        let place = [self.source.i32()?, self.source.i32()?];
        let lowest = self.source.i32()?;
        let count = usize::from(self.source.u16()?);
        if place != [at.x, at.z] || count == 0 || count > MOST_SECTIONS {
            return None;
        }
        let highest = lowest.checked_add(i32::try_from(count).ok()? - 1)?;
        self.source.take(if self.form >= 2 { 16 } else { 8 })?;
        let maps = self.source.u8()?.count_ones() as usize;
        let bits = (count * 16 + 1).next_power_of_two().trailing_zeros();
        self.source.take(maps * words_for(256, bits) * 8)?;
        if flags & 8 != 0 {
            self.source.block()?;
        }
        for _ in 0..self.source.u16()? {
            let number = self.source.u16()?;
            let length = usize::from(self.source.u16()?);
            let name = std::str::from_utf8(self.source.take(length)?).ok()?;
            let biome = self.names.biome(name);
            self.biomes.push((number, biome));
        }

        let mut sections = Vec::with_capacity(count);
        for y in lowest..=highest {
            let blocks = self.blocks()?;
            let biomes = if self.form >= 3 {
                self.biomes::<SECTION_BLOCKS>(8)?
            } else {
                self.biomes::<64>(3)?
            };
            let biomes = Some(biomes);
            sections.push(OldSection {
                y,
                blocks,
                biomes,
                unjoined: None,
            });
        }
        if self.form >= 3 && self.source.u8()? != 0 {
            for _ in 0..count {
                self.biomes::<64>(3)?;
            }
        }
        for _ in 0..2 * (count + 2) {
            let length = match self.source.u8()? {
                0 => 0,
                1 => 1,
                2 => 2048,
                _ => return None,
            };
            self.source.take(length)?;
        }

        let mut block_entities = Vec::new();
        for _ in 0..self.source.u32()? {
            let place = [self.source.i32()?, self.source.i32()?, self.source.i32()?];
            let place = BlockPos::new(place[0], place[1], place[2]);
            self.source.u16()?;
            let data = self.source.block()?.strip_prefix(&[10])?;
            let limits = Limits::of_bytes(super::MOST_RECORD);
            let data = EncodedCompound::from_bytes(data, limits).ok()?;
            let data = data.decode(limits).ok()?;
            match block_entity(at, data) {
                Ok(Some((own, data))) if own == place => block_entities.push((own, data)),
                Ok(_) => return None,
                Err(error) => return Some(Err(error)),
            }
        }
        Some(Ok(OldChunk {
            heights: lowest..=highest,
            sections,
            block_entities,
            upgraded: 0,
            has_biomes: true,
            unknown: self.names.unknown,
            origin: self.names.origin,
        }))
    }

    fn varint(&mut self) -> Option<u16> {
        let mut number = 0;
        for shift in [0, 7, 14] {
            let byte = self.source.u8()?;
            number |= u32::from(byte & 127) << shift;
            if byte < 128 {
                return u16::try_from(number).ok();
            }
        }
        None
    }

    fn state(&mut self, number: u16) -> Option<StateId> {
        match self.state_names {
            None => self.tables.states.state(number),
            Some(names) => {
                let name = names.0.get(usize::from(number))?;
                Some(self.names.state(name))
            }
        }
    }

    fn biome(&self, number: u16) -> Option<BiomeId> {
        let known = self.biomes.iter().find(|(known, _)| *known == number);
        known.map(|&(_, biome)| biome)
    }

    fn blocks(&mut self) -> Option<Section> {
        let (numbers, places) = self.container::<SECTION_BLOCKS>([4, 8])?;
        let palette: Option<Vec<_>> = numbers.into_iter().map(|n| self.state(n)).collect();
        section(&palette?, &places).ok()
    }

    /// The biomes for each block, or for each cell of 4 × 4 × 4 spread over its blocks.
    fn biomes<const COUNT: usize>(&mut self, most: u8) -> Option<Section<BiomeId>> {
        let (numbers, places) = self.container::<COUNT>([1, most])?;
        // The game leaves numbers in the palette that no block has any more, without a name.
        let palette = numbers.into_iter().map(|number| self.biome(number));
        let palette: Vec<_> = palette.map(|b| b.unwrap_or(BiomeId::KEEP)).collect();
        if let Ok(cells) = <&[u16; 64]>::try_from(&places[..]) {
            return section(&palette, &spread(cells)).ok();
        }
        section(&palette, places[..].try_into().ok()?).ok()
    }

    /// Numbers and for each block the place of its own among them. Between so many and so many bits
    /// a palette comes first, above they stand for themselves.
    fn container<const COUNT: usize>(
        &mut self,
        [least, most]: [u8; 2],
    ) -> Option<(Vec<u16>, [u16; COUNT])> {
        let mut places = [0; COUNT];
        let bits = self.source.u8()?;
        if bits == 0 {
            return Some((vec![self.varint()?], places));
        }
        let mut palette = Vec::new();
        if (least..=most).contains(&bits) {
            let count = self.varint()?;
            if count == 0 || count > 1 << bits {
                return None;
            }
            for _ in 0..count {
                palette.push(self.varint()?);
            }
        }
        let words = self
            .source
            .take(words_for(COUNT, bits.into()).checked_mul(8)?)?;
        let words = words
            .as_chunks::<8>()
            .0
            .iter()
            .copied()
            .map(u64::from_be_bytes);
        unpack(words, bits.into(), &mut places)?;
        if palette.is_empty() {
            palette = places.to_vec();
            palette.sort_unstable();
            palette.dedup();
            for place in &mut places {
                *place = u16::try_from(palette.binary_search(place).ok()?).ok()?;
            }
        }
        Some((palette, places))
    }
}
