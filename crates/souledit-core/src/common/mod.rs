//! What the rest of the core is built from. The parts import only each other and outside crates.

pub mod biome;
pub mod buffers;
pub(crate) mod bytes;
pub mod context;
pub mod coordinates;
pub mod light;
pub mod marks;
pub mod memory;
pub mod nbt;
pub mod noise;
pub mod noise_field;
pub mod random;
pub mod section;
pub mod shape;
pub mod shared;
pub mod slant;
pub mod state;
pub mod storage;
pub mod tables;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use soulkit::pos;

/// A text of somebody else as it can be shown and logged: without line breaks, colour codes and
/// whatever else no name in the game has.
pub fn harmless(text: &str) -> String {
    let shown = |c: char| {
        if c == ' ' || c.is_ascii_graphic() {
            c
        } else {
            '?'
        }
    };
    text.chars().map(shown).collect()
}
