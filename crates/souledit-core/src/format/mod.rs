//! Schematic files: buildings as files that other editors read too.
//!
//! A format is one file here and one line in [`FORMATS`]. Reading and writing go in small steps
//! that always end, and hold only a small part of the file. Reading looks at a file twice: first
//! at its [`Outline`], from which a format recognises its files and finds sizes and versions
//! wherever they stand, then at the content.

mod ancient;
mod commands;
mod error;
mod filling;
mod legacy;
mod litematic;
mod load;
mod numbered;
mod outline;
mod palette;
mod parts;
mod save;
mod sponge;
mod structure;
#[cfg(test)]
mod tests;
mod upgrading;
mod view;

use std::fmt::Debug;

pub use error::FormatError;
pub use load::{LeftOut, LoadOrder, Loaded, Loading, MOST_UNPACKED, SchematicFile};
pub use outline::Outline;
pub use save::{SaveOrder, Saving};

use parts::{Header, Parts};
use save::Out;
use view::View;

/// All formats, first those that count more when a name or an extension fits several.
pub const FORMATS: &[&Format] = &[
    &sponge::V3,
    &sponge::V2,
    &sponge::V1,
    &structure::STRUCTURE,
    &litematic::LITEMATIC,
    &legacy::LEGACY,
];

/// A format of schematic files.
#[derive(Debug)]
pub struct Format {
    /// The name shown and other names that can be typed.
    pub names: &'static [&'static str],
    /// How its files end, without the dot.
    pub extension: &'static str,
    /// Whether it has room for biomes.
    pub keeps_biomes: bool,
    /// Whether it has room for entities.
    pub keeps_entities: bool,
    /// Whether a file is of this format.
    recognises: fn(&Outline) -> bool,
    /// Reads the outline and says how the content is read.
    read: fn(&Outline) -> Result<Header, FormatError>,
    /// How files are written; `None` if they are only read.
    write: Option<Writer>,
}

/// How a format writes files.
#[derive(Debug)]
struct Writer {
    /// The name of the outermost compound.
    root: &'static str,
    /// Begins a file.
    begin: fn(&View) -> Result<Box<dyn Writes>, FormatError>,
}

/// Reads the content of a file.
trait Reads: Debug + Send {
    /// Takes the next few events; `true` when the file is over.
    fn step(&mut self, stream: &mut load::Source, parts: &mut Parts) -> Result<bool, FormatError>;
}

/// Writes the content of a file.
trait Writes: Debug + Send {
    /// Writes the next few KiB; `true` when all is written but the end of the outermost compound.
    fn step(&mut self, view: &View, out: &mut Out) -> Result<bool, FormatError>;
}

impl Format {
    /// The name shown.
    pub fn name(&self) -> &'static str {
        self.names.first().copied().unwrap_or_default()
    }

    /// Whether files can be written.
    pub const fn is_written(&self) -> bool {
        self.write.is_some()
    }

    /// The format of a name, whatever its case.
    pub fn named(name: &str) -> Option<&'static Self> {
        let is_called = |format: &&&Self| format.names.iter().any(|n| n.eq_ignore_ascii_case(name));
        FORMATS.iter().find(is_called).copied()
    }
}

impl PartialEq for Format {
    fn eq(&self, other: &Self) -> bool {
        self.names == other.names
    }
}

impl Eq for Format {}

/// As many bytes of a file, unpacked, as a step reads or writes at most, apart from single block
/// entities.
const PIECE: usize = 1 << 15;

/// As many sections as a step packs or counts.
const SECTIONS: usize = 32;

/// As many entities as a step writes.
const ENTITIES: usize = 64;
