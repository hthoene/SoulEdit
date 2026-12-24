//! Commands that select an area, and the clicks of the wand.

mod change;
mod fuzzy;
mod reading;
#[cfg(test)]
mod tests;

use soulkit::area;

use crate::Command;

area! { Command:
    chunk, contract, count, distr, drawsel, expand, hpos1, hpos2, inset, outset, pos, pos1, pos2,
    sel, shift, size, toggleeditwand, trim, wand, wer,
}

pub use change::{click, shown};
pub use distr::Distribution;
/// The command whose permission lets the wand work.
pub static WAND: crate::Command = wand::COMMAND;
