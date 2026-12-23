//! The light of sections, as the server computes it.

use super::pos::{BlockIndex, SECTION_BLOCKS};

/// Two levels of 0 to 15 in each byte, the block with the lower index in the lower half.
pub type Levels = [u8; SECTION_BLOCKS / 2];

/// The light in a section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionLight {
    /// What comes from the sky, whatever the time of day.
    pub sky: Levels,
    /// What comes from blocks such as torches.
    pub block: Levels,
}

impl SectionLight {
    /// Without any light.
    pub const DARK: Self = Self {
        sky: [0; SECTION_BLOCKS / 2],
        block: [0; SECTION_BLOCKS / 2],
    };
}

/// The level of a block.
pub const fn level(levels: &Levels, block: BlockIndex) -> u8 {
    let place = block.get();
    levels[place / 2] >> (place % 2 * 4) & 15
}

/// Changes the level of a block; higher ones than 15 are 15.
pub fn set_level(levels: &mut Levels, block: BlockIndex, level: u8) {
    let place = block.get();
    let shift = place % 2 * 4;
    let byte = &mut levels[place / 2];
    *byte = *byte & !(15 << shift) | level.min(15) << shift;
}
