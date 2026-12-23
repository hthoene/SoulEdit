//! The form of a section that waits: as small as possible, unpacked before use.

use super::Section;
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
