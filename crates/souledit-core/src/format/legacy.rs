//! The files from before Minecraft 1.13, whose blocks are numbers, after the public description of
//! the format (minecraft.wiki, "Schematic file format"). Only reading.
//!
//! A block is a kind, a byte in `Blocks`, and a data value, a byte in `Data` of which 4 bits count;
//! both first along x, then z, then y. Kinds above 255, which only mods had, have more bits in
//! `AddBlocks` (two blocks per byte, the first in the high half) or in `Add` (one per byte). What
//! the numbers mean is found out afterwards, see [`numbered`](super::numbered).

use super::load::Source;
use super::parts::{Header, Parts};
use super::{Format, FormatError, Outline, PIECE, Reads};
use crate::common::nbt::{Event, Limits, Tag};
use crate::common::state::DataVersion;
use crate::entity::three;

/// The format.
pub const LEGACY: Format = Format {
    names: &["legacy", "mcedit", "mce", "schematic"],
    extension: "schematic",
    keeps_biomes: false,
    keeps_entities: true,
    recognises: |outline| outline.has("Materials") && outline.has("Blocks"),
    read,
    write: None,
};

/// A file does not tell its version of the game. This is the last one that has written such files,
/// 1.12.2.
const VERSION: DataVersion = DataVersion(1343);
/// What `Materials` says of a file with the numbers of the game's Java edition.
const JAVA: &str = "Alpha";
/// An entity or block entity may take so much memory while it is read.
const ENTITY: Limits = Limits::of_bytes(16 << 20);

fn read(outline: &Outline) -> Result<Header, FormatError> {
    let mut size = [0; 3];
    for (into, name) in size.iter_mut().zip(["Width", "Height", "Length"]) {
        // 16 bits without a sign, which NBT has with one.
        let number = outline.number(name).ok_or(FormatError::Damaged)?;
        let number = if number < 0 {
            number + (1 << 16)
        } else {
            number
        };
        *into = u16::try_from(number)
            .map_err(|_| FormatError::Damaged)?
            .into();
    }
    if size.contains(&0) || outline.length("Blocks") == 0 {
        return Err(FormatError::NoBlocks);
    }
    let three = |name: &str| {
        ["X", "Y", "Z"].map(|axis| outline.int(&format!("{name}{axis}")).unwrap_or_default())
    };
    Ok(Header {
        size,
        corner: three("WEOrigin"),
        offset: three("WEOffset"),
        version: VERSION,
        has_numbers: true,
        entities: outline.length("Entities"),
        is_relative: false,
        content: Box::new(Reading {
            array: None,
            has_high: false,
            bytes: vec![0; PIECE / 2],
            numbers: Vec::with_capacity(PIECE),
        }),
    })
}

/// Reads the content of a file.
#[derive(Debug)]
struct Reading {
    /// The array that is being read, and how many blocks are still to come.
    array: Option<(Array, u64)>,
    has_high: bool,
    bytes: Vec<u8>,
    numbers: Vec<u16>,
}

/// What an array tells of each block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Array {
    /// The lower byte of the kind.
    Kinds,
    /// The data value.
    Data,
    /// The higher bits of the kind.
    High,
    /// The same, two blocks per byte.
    Halves,
}

impl Array {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "Blocks" => Self::Kinds,
            "Data" => Self::Data,
            "Add" => Self::High,
            "AddBlocks" => Self::Halves,
            _ => return None,
        })
    }
}

impl Reading {
    /// Reads the next numbers of the array; `true` at its end.
    fn read_array(&mut self, stream: &mut Source, parts: &mut Parts) -> Result<bool, FormatError> {
        let Some((array, left)) = &mut self.array else {
            return Ok(true);
        };
        let count = stream.read(&mut self.bytes)?;
        if count == 0 {
            return Ok(true);
        }
        let bytes = self.bytes[..count].iter().map(|&byte| u16::from(byte));
        self.numbers.clear();
        match array {
            Array::Kinds => self.numbers.extend(bytes),
            Array::Data | Array::High => self.numbers.extend(bytes.map(|byte| byte & 15)),
            Array::Halves => {
                self.numbers
                    .extend(bytes.flat_map(|byte| [byte >> 4, byte & 15]));
            }
        }
        // Halves can have one too many, and some editors write a byte more.
        let count = usize::try_from(*left).unwrap_or(usize::MAX);
        self.numbers.truncate(count);
        *left -= self.numbers.len() as u64;
        let into = match array {
            Array::Kinds => &mut parts.blocks,
            Array::Data => parts.numbers()?.data(),
            Array::High | Array::Halves => parts.numbers()?.high()?,
        };
        into.append(&self.numbers)?;
        Ok(false)
    }

    /// Begins an array of so many bytes.
    fn begin(&mut self, array: Array, length: u32, parts: &Parts) -> Result<(), FormatError> {
        let volume = parts.place().0.volume();
        let length = u64::from(length);
        let fits = match array {
            Array::Halves => length >= volume.div_ceil(2),
            _ => length == volume,
        };
        let is_high = matches!(array, Array::High | Array::Halves);
        if !fits || is_high && self.has_high {
            return Err(FormatError::Damaged);
        }
        self.has_high |= is_high;
        self.array = Some((array, volume));
        Ok(())
    }
}

impl Reads for Reading {
    fn step(&mut self, stream: &mut Source, parts: &mut Parts) -> Result<bool, FormatError> {
        if self.array.is_some() {
            if self.read_array(stream, parts)? {
                self.array = None;
            }
            return Ok(false);
        }
        let end = stream.position() + PIECE as u64;
        while stream.position() < end {
            if !stream.skip(PIECE as u64)? {
                return Ok(false);
            }
            let outside = stream.path().len();
            let Some(event) = stream.next_event()? else {
                let is_whole = parts.blocks.is_whole() && parts.numbers()?.is_whole();
                return is_whole.then_some(true).ok_or(FormatError::Damaged);
            };
            let path = stream.path();
            match event {
                Event::Value(name, Tag::String(kind))
                    if path.is_empty() && *name == *"Materials" =>
                {
                    if kind != JAVA {
                        return Err(FormatError::Unread(match &*kind {
                            "Pocket" => "Pocket",
                            "Classic" => "Classic",
                            _ => return Err(FormatError::Unknown),
                        }));
                    }
                }
                Event::Numbers { name, numbers } if path.is_empty() && numbers.size == 1 => {
                    if let Some(array) = Array::named(&name) {
                        self.begin(array, numbers.length, parts)?;
                        return Ok(false);
                    }
                }
                Event::Compound(_) if path.get(..outside) == Some("TileEntities") => {
                    let data = stream.compound(ENTITY)?;
                    let at = ["x", "y", "z"].map(|axis| match data.get(axis) {
                        Some(&Tag::Int(at)) => Some(at),
                        _ => None,
                    });
                    let [Some(x), Some(y), Some(z)] = at else {
                        return Err(FormatError::Damaged);
                    };
                    parts.block_entity([x, y, z], None, data)?;
                }
                Event::Compound(_) if path.get(..outside) == Some("Entities") => {
                    let data = stream.compound(ENTITY)?;
                    let pos = data.get("Pos").and_then(three);
                    parts.entity(pos, None, data)?;
                }
                _ => {}
            }
        }
        Ok(false)
    }
}
