//! The form of a section that waits: as small as possible, unpacked before use.

use super::{BlockEntity, Section, SectionContent};
use crate::common::biome::BiomeId;
use crate::common::bytes::{Bytes, put_block};
use crate::common::nbt::{EncodedCompound, Limits};
use crate::common::pos::{BlockIndex, SECTION_BLOCKS};
use crate::common::state::StateId;

/// A section whose indices take 4, 8 or 16 bits; one value everywhere takes no indices.
#[derive(Clone, Debug)]
pub struct PackedSection<T = StateId>(Form<T>);

#[derive(Clone, Debug)]
enum Form<T> {
    Uniform(T),
    /// Up to 16 values, two blocks per byte, the first in the low half.
    Half(Box<[T]>, Box<[u8; SECTION_BLOCKS / 2]>),
    /// Up to 256 values.
    Byte(Box<[T]>, Box<[u8; SECTION_BLOCKS]>),
    Full(Box<[T]>, Box<[u16; SECTION_BLOCKS]>),
}

impl<T: Copy + Eq> PackedSection<T> {
    /// Packs a section, after dropping the palette entries it does not need.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "indices are below the palette's length, which is checked for each form"
    )]
    pub fn pack(section: &mut Section<T>) -> Self {
        section.compact();
        let palette = section.palette();
        let Some(indices) = section.indices() else {
            return Self(Form::Uniform(palette[0]));
        };
        Self(match palette.len() {
            0..=16 => {
                let mut packed = Box::new([0; SECTION_BLOCKS / 2]);
                for (byte, [low, high]) in packed.iter_mut().zip(indices.as_chunks().0) {
                    *byte = (low | high << 4) as u8;
                }
                Form::Half(palette.into(), packed)
            }
            17..=256 => {
                let mut packed = Box::new([0; SECTION_BLOCKS]);
                for (byte, index) in packed.iter_mut().zip(indices) {
                    *byte = *index as u8;
                }
                Form::Byte(palette.into(), packed)
            }
            _ => Form::Full(palette.into(), Box::new(*indices)),
        })
    }

    /// Writes the content into a working buffer.
    pub fn unpack(&self, into: &mut Section<T>) {
        match &self.0 {
            Form::Uniform(value) => into.fill(*value),
            Form::Half(palette, packed) => {
                let indices = into.replace_content(palette);
                for ([low, high], byte) in indices.as_chunks_mut().0.iter_mut().zip(&**packed) {
                    (*low, *high) = (u16::from(byte & 15), u16::from(byte >> 4));
                }
            }
            Form::Byte(palette, packed) => {
                let indices = into.replace_content(palette);
                for (index, byte) in indices.iter_mut().zip(&**packed) {
                    *index = u16::from(*byte);
                }
            }
            Form::Full(palette, packed) => into.replace_content(palette).copy_from_slice(&**packed),
        }
    }

    /// The value everywhere, if there is only one.
    pub fn as_uniform(&self) -> Option<T> {
        match self.0 {
            Form::Uniform(value) => Some(value),
            _ => None,
        }
    }

    /// The values that occur.
    pub fn palette(&self) -> &[T] {
        match &self.0 {
            Form::Uniform(value) => std::slice::from_ref(value),
            Form::Half(palette, _) | Form::Byte(palette, _) | Form::Full(palette, _) => palette,
        }
    }

    /// The value of one block. For many blocks [`unpack`](Self::unpack) first.
    pub fn get(&self, block: BlockIndex) -> T {
        let at = block.get();
        match &self.0 {
            Form::Uniform(value) => *value,
            Form::Half(palette, packed) => {
                palette[usize::from(packed[at / 2] >> (at % 2 * 4) & 15)]
            }
            Form::Byte(palette, packed) => palette[usize::from(packed[at])],
            Form::Full(palette, packed) => palette[usize::from(packed[at])],
        }
    }

    /// Appends the content for [`read`](Self::read), with the numbers of this run of the server.
    pub(crate) fn write(&self, mut number: impl FnMut(T) -> u16, out: &mut Vec<u8>) {
        let mut start = |palette: &[T], out: &mut Vec<u8>| {
            // One more than 4096 does not come up, there are no more blocks.
            let count = u16::try_from(palette.len()).unwrap_or(u16::MAX);
            out.extend_from_slice(&count.to_le_bytes());
            out.extend(palette.iter().flat_map(|&v| number(v).to_le_bytes()));
        };
        match &self.0 {
            Form::Uniform(value) => start(&[*value], out),
            Form::Half(palette, packed) => {
                start(palette, out);
                out.extend_from_slice(&**packed);
            }
            Form::Byte(palette, packed) => {
                start(palette, out);
                out.extend_from_slice(&**packed);
            }
            Form::Full(palette, packed) => {
                start(palette, out);
                out.extend(packed.iter().flat_map(|index| index.to_le_bytes()));
            }
        }
    }

    /// Reads what [`write`](Self::write) has written. `None` if it makes no sense.
    pub(crate) fn read(bytes: &mut Bytes<'_>, value: impl Fn(u16) -> Option<T>) -> Option<Self> {
        let count = usize::from(bytes.u16()?);
        let palette: Box<[T]> = (0..count)
            .map(|_| value(bytes.u16()?))
            .collect::<Option<_>>()?;
        Some(Self(match count {
            0 => return None,
            1 => Form::Uniform(palette[0]),
            2..=16 => {
                let packed = Box::new(bytes.array()?);
                let fits =
                    |&byte: &u8| usize::from(byte & 15) < count && usize::from(byte >> 4) < count;
                packed
                    .iter()
                    .all(fits)
                    .then_some(Form::Half(palette, packed))?
            }
            17..=256 => {
                let packed = Box::new(bytes.array()?);
                let fits = |&byte: &u8| usize::from(byte) < count;
                packed
                    .iter()
                    .all(fits)
                    .then_some(Form::Byte(palette, packed))?
            }
            _ => {
                let mut packed = Box::new([0; SECTION_BLOCKS]);
                for index in &mut *packed {
                    *index = bytes.u16().filter(|&index| usize::from(index) < count)?;
                }
                Form::Full(palette, packed)
            }
        }))
    }

    /// The memory it takes, for the engine's bound.
    pub fn bytes(&self) -> usize {
        size_of::<Self>()
            + match &self.0 {
                Form::Uniform(_) => 0,
                Form::Half(palette, packed) => size_of_val(&**palette) + size_of_val(&**packed),
                Form::Byte(palette, packed) => size_of_val(&**palette) + size_of_val(&**packed),
                Form::Full(palette, packed) => size_of_val(&**palette) + size_of_val(&**packed),
            }
    }
}

/// More than the data of one block entity ever takes.
const NBT_LIMITS: Limits = Limits::of_bytes(256 << 20);

/// Everything a section holds while it waits.
#[derive(Debug)]
pub(crate) struct PackedContent {
    /// The states, [`StateId::KEEP`] for what is not meant.
    pub blocks: PackedSection,
    pub entities: Box<[BlockEntity]>,
    pub biomes: Option<PackedSection<BiomeId>>,
}

impl PackedContent {
    /// Packs a content without changing it; `buffer` is only for work.
    pub fn copy_of(content: &SectionContent, buffer: &mut SectionContent) -> Self {
        buffer.blocks.copy_from(&content.blocks);
        Self {
            blocks: PackedSection::pack(&mut buffer.blocks),
            entities: content.block_entities.as_slice().into(),
            biomes: content.biomes.as_ref().map(|biomes| {
                let buffer = buffer.biomes_mut();
                buffer.copy_from(biomes);
                PackedSection::pack(buffer)
            }),
        }
    }

    /// Packs what is not needed any more.
    pub fn pack(content: &mut SectionContent) -> Self {
        Self {
            blocks: PackedSection::pack(&mut content.blocks),
            entities: std::mem::take(&mut content.block_entities).into(),
            biomes: content.biomes.as_mut().map(PackedSection::pack),
        }
    }

    /// Whether it changes nothing when it is written.
    pub fn is_keep(&self) -> bool {
        let biomes = self.biomes.as_ref();
        self.blocks.as_uniform() == Some(StateId::KEEP)
            && self.entities.is_empty()
            && biomes.is_none_or(|biomes| biomes.as_uniform() == Some(BiomeId::KEEP))
    }

    /// The memory it takes.
    pub fn bytes(&self) -> usize {
        let data = self.entities.iter().map(|e| e.data.as_bytes().len());
        self.blocks.bytes()
            + self.biomes.as_ref().map_or(0, PackedSection::bytes)
            + size_of_val(&*self.entities)
            + data.sum::<usize>()
    }

    /// The working form.
    pub fn unpack(&self, y: i32) -> SectionContent {
        let mut content = SectionContent::keep(y);
        self.unpack_into(&mut content);
        content
    }

    /// Replaces the content of a buffer.
    pub fn unpack_into(&self, content: &mut SectionContent) {
        content.reset(content.y);
        self.blocks.unpack(&mut content.blocks);
        content.block_entities.extend_from_slice(&self.entities);
        if let Some(biomes) = &self.biomes {
            biomes.unpack(content.biomes_mut());
        }
    }

    /// Appends it with the numbers that states and biomes shall have there.
    pub fn write(
        &self,
        (state, biome): (impl FnMut(StateId) -> u16, impl FnMut(BiomeId) -> u16),
        out: &mut Vec<u8>,
    ) {
        self.blocks.write(state, out);
        out.push(u8::from(self.biomes.is_some()));
        if let Some(biomes) = &self.biomes {
            biomes.write(biome, out);
        }
        for entity in &self.entities {
            let block = u16::try_from(entity.block.get()).unwrap_or(u16::MAX);
            out.extend_from_slice(&block.to_le_bytes());
            put_block(out, entity.data.as_bytes());
        }
    }

    /// Reads what [`write`](Self::write) has written. `None` if it makes no sense.
    pub fn read(
        bytes: &[u8],
        (state, biome): (
            impl Fn(u16) -> Option<StateId>,
            impl Fn(u16) -> Option<BiomeId>,
        ),
    ) -> Option<Self> {
        let bytes = &mut Bytes(bytes);
        let blocks = PackedSection::read(bytes, state)?;
        let biomes = match bytes.u8()? {
            0 => None,
            _ => Some(PackedSection::read(bytes, biome)?),
        };
        let mut entities = Vec::new();
        while !bytes.is_empty() {
            let block = BlockIndex::new(bytes.u16()?.into())?;
            let data = EncodedCompound::from_bytes(bytes.block()?, NBT_LIMITS).ok()?;
            entities.push(BlockEntity { block, data });
        }
        Some(Self {
            blocks,
            entities: entities.into(),
            biomes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_keeps_every_block_and_takes_the_smallest_form() {
        for (kinds, bytes) in [(1, 32), (2, 2100), (16, 2112), (17, 4166), (256, 4640)] {
            let mut section = Section::uniform(StateId::KEEP);
            let choices: Vec<_> = (0..kinds).filter_map(StateId::new).collect();
            section.fill_with(&crate::common::section::BlockSet::FULL, &choices, |i| {
                i.get() * 7 % choices.len()
            });
            let packed = PackedSection::pack(&mut section);
            assert!(packed.bytes() <= bytes, "{kinds}: {}", packed.bytes());
            let mut unpacked = Section::uniform(StateId::KEEP);
            packed.unpack(&mut unpacked);
            assert_eq!(unpacked, section);
            assert!(BlockIndex::all().all(|i| packed.get(i) == section.get(i)));

            let mut bytes = Vec::new();
            packed.write(StateId::get, &mut bytes);
            let read =
                |bytes: &[u8]| PackedSection::read(&mut Bytes(bytes), |id| StateId::new(id.into()));
            read(&bytes).unwrap().unpack(&mut unpacked);
            assert_eq!(unpacked, section);
            assert!(read(&bytes[..bytes.len() - 1]).is_none());
        }
    }

    #[test]
    fn a_section_of_many_states_survives_packing() {
        let mut section = Section::uniform(StateId::KEEP);
        for i in BlockIndex::all() {
            section.set(i, StateId::new(u32::try_from(i.get()).unwrap()).unwrap());
        }
        let packed = PackedSection::pack(&mut section);
        let mut unpacked = Section::uniform(StateId::KEEP);
        packed.unpack(&mut unpacked);
        assert_eq!(unpacked, section);
    }
}
