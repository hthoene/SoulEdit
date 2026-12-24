//! Which blocks stand for the colours of one edit: for patterns that change the colour of a block,
//! and for images.

use std::sync::Arc;

use super::{BlockColors, BlockId, Color, StateId, StateSet, StateTable, Wanted};

/// How many blocks are found for a colour, for edits that take one of them at random.
pub const CHOICES: usize = 3;

/// Any lightness.
const ANY: (f32, f32) = (f32::NEG_INFINITY, f32::INFINITY);

/// The blocks an edit may choose from, and their colours.
#[derive(Clone, Debug)]
pub struct Matching {
    /// The blocks of the server.
    pub table: Arc<StateTable>,
    /// Their colours.
    pub colors: Arc<BlockColors>,
    /// How uneven a block may look, from 0 to 100.
    pub max_unevenness: u8,
    /// States that may not be put.
    pub forbidden: StateSet,
}

impl Matching {
    /// The blocks that come nearest to a colour among those with a lightness between two others,
    /// the best first.
    pub fn nearest(&self, color: Color, lightness: (f32, f32)) -> [Option<BlockId>; CHOICES] {
        let wanted = Wanted {
            color,
            lightness,
            max_unevenness: self.max_unevenness,
            forbidden: &self.forbidden,
        };
        self.colors.nearest(&self.table, &wanted)
    }

    /// The states that come nearest to `0xrrggbb`, the best first.
    pub fn states(&self, rgb: u32) -> [Option<StateId>; CHOICES] {
        let found = self.nearest(Color::rgb(rgb), ANY);
        found.map(|id| Some(self.table.block(id?).default_state()))
    }
}
