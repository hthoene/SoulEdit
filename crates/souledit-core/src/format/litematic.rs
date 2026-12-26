//! The files of the client mod Litematica, read only. The format has no specification. What is
//! known here comes from public descriptions: what its author answers in public, and the
//! documentation of other programs that read such files.
//!
//! A file has regions: boxes with a place relative to the origin of the whole, each with a palette
//! of its own. A size below zero reaches from that place towards smaller coordinates. The blocks
//! are numbers of the palette from the lowest corner on, first along x, then z, then y. Each takes
//! as many bits as the palette needs, at least 2, the lowest bits of a long first, and a number
//! can begin in one long and end in the next. Number 0 is air.

use super::filling::{NOTHING, Rows};
use super::load::Source;
use super::palette::state_text;
use super::parts::{FARTHEST, Header, Parts};
use super::{Format, FormatError, Outline, PIECE, Reads};
use crate::common::nbt::{Compound, Event, Limits, Tag};
use crate::common::pos::{BlockBox, BlockPos};
use crate::common::state::DataVersion;
use crate::entity::three;

/// The format.
pub const LITEMATIC: Format = Format {
    names: &["litematic", "litematica"],
    extension: "litematic",
    keeps_biomes: false,
    keeps_entities: true,
    recognises: |outline| {
        outline.has("Regions") && (outline.has("MinecraftDataVersion") || outline.has("Version"))
    },
    read,
    write: None,
};

/// What holds the regions.
const REGIONS: &str = "Regions";
/// A block entity or an entity may take so much memory while it is read.
const ENTITY: Limits = Limits::of_bytes(16 << 20);
/// As many bits as a number takes at most here.
const MOST_BITS: usize = 16;

/// A part of the file.
#[derive(Debug)]
struct Region {
    /// Its place among the entries of the file's regions.
    place: u32,
    /// The corner that the file names. It is the lowest one if no size is below zero.
    corner: BlockPos,
    /// Its blocks as far as they have come.
    rows: Rows,
    /// The number that its number 0 has here; the others follow.
    first: u16,
    /// How many names its palette has, and how many have come.
    names: [u32; 2],
}

/// Three numbers that stand in a compound.
fn three_of(outline: &Outline, path: &str) -> Result<[i64; 3], FormatError> {
    let mut three = [0; 3];
    for (into, axis) in three.iter_mut().zip(["x", "y", "z"]) {
        let number = outline.int(&format!("{path}/{axis}"));
        *into = number.ok_or(FormatError::Damaged)?.into();
    }
    Ok(three)
}

fn position([x, y, z]: [i64; 3]) -> Result<BlockPos, FormatError> {
    let near = |at: i64| {
        let at = i32::try_from(at).ok();
        at.filter(|at| at.unsigned_abs() <= FARTHEST)
            .ok_or(FormatError::Damaged)
    };
    Ok(BlockPos::new(near(x)?, near(y)?, near(z)?))
}

fn read(outline: &Outline) -> Result<Header, FormatError> {
    let mut regions: Vec<Region> = Vec::new();
    let (mut entities, mut first) = (0, 0);
    for (place, path) in outline.compounds(REGIONS) {
        let corner = three_of(outline, &format!("{path}/Position"))?;
        let size = three_of(outline, &format!("{path}/Size"))?;
        if size.contains(&0) {
            return Err(FormatError::Damaged);
        }
        let other = std::array::from_fn(|axis| corner[axis] + size[axis] - size[axis].signum());
        let corner = position(corner)?;
        let bounds = BlockBox::new(corner, position(other)?);
        let names = outline.length(&format!("{path}/BlockStatePalette"));
        let next = u64::from(first) + names;
        let is_over_others = regions
            .iter()
            .any(|region| region.rows.bounds().intersection(&bounds).is_some());
        regions.push(Region {
            place,
            corner,
            // Where regions overlap the later one counts, but its air removes nothing.
            rows: Rows::new(bounds, is_over_others.then_some(first)),
            first,
            names: [u32::try_from(names).unwrap_or(u32::MAX), 0],
        });
        let next = u16::try_from(next).ok();
        first = next.ok_or(FormatError::TooManyStates {
            most: NOTHING.into(),
        })?;
        entities += outline.length(&format!("{path}/Entities"));
    }
    let bounds = regions.iter().map(|region| *region.rows.bounds());
    let bounds = bounds.reduce(|all, bounds| all.union(&bounds));
    let bounds = bounds.ok_or(FormatError::NoBlocks)?;
    // The origin of the whole is where the file is pasted. Where it was in the world is not told.
    let corner = [bounds.min().x, bounds.min().y, bounds.min().z];
    Ok(Header {
        size: bounds.size(),
        corner,
        offset: corner,
        version: DataVersion(outline.int("MinecraftDataVersion").unwrap_or(0)),
        has_numbers: false,
        entities,
        is_relative: true,
        content: Box::new(Reading {
            regions,
            corner: bounds.min(),
            entries: 0,
            volume: 0,
            open: None,
            numbers: None,
            bytes: vec![0; PIECE / 8 * MOST_BITS],
            unpacked: Vec::new(),
        }),
    })
}

/// Reads the content of a file.
#[derive(Debug)]
struct Reading {
    regions: Vec<Region>,
    /// The lowest corner of all.
    corner: BlockPos,
    /// The entries that the compound of the regions has had so far.
    entries: u32,
    /// The blocks of all regions that have begun.
    volume: u64,
    /// The region that has begun, by its number in the list, and its path.
    open: Option<(usize, String)>,
    /// The blocks of that region that are being read.
    numbers: Option<Numbers>,
    bytes: Vec<u8>,
    unpacked: Vec<u16>,
}

/// Numbers of a few bits each, packed into longs.
#[derive(Clone, Copy, Debug)]
struct Numbers {
    bits: u32,
    /// The lowest bits of a number that ends in the next long, and how many these are.
    begun: (u64, u32),
}

impl Numbers {
    /// For a palette of so many names.
    fn of(names: u32) -> Self {
        let bits = names.saturating_sub(1).bit_width();
        Self {
            bits: bits.max(2),
            begun: (0, 0),
        }
    }

    /// The longs that a box takes.
    fn longs(self, blocks: u64) -> u64 {
        blocks.saturating_mul(self.bits.into()).div_ceil(64)
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "a palette has less than 65,536 names, so a number has at most 16 bits"
    )]
    fn unpack(&mut self, longs: &[u8], into: &mut Vec<u16>) {
        let (bits, mask) = (self.bits, (1 << self.bits) - 1);
        let (mut begun, mut have) = self.begun;
        for long in longs.as_chunks().0 {
            let mut long = u64::from_be_bytes(*long);
            let mut left = u64::BITS;
            if have > 0 {
                into.push(((begun | long << have) & mask) as u16);
                long >>= bits - have;
                left -= bits - have;
            }
            while left >= bits {
                into.push((long & mask) as u16);
                long >>= bits;
                left -= bits;
            }
            (begun, have) = (long, left);
        }
        self.begun = (begun, have);
    }
}

impl Reads for Reading {
    fn step(&mut self, stream: &mut Source, parts: &mut Parts) -> Result<bool, FormatError> {
        if self.numbers.is_some() {
            self.read_blocks(stream, parts)?;
            return Ok(false);
        }
        let end = stream.position() + PIECE as u64;
        while stream.position() < end {
            if !stream.skip(PIECE as u64)? {
                return Ok(false);
            }
            let outside = stream.path().len();
            let Some(event) = stream.next_event()? else {
                let is_whole = |region: &Region| {
                    let [names, named] = region.names;
                    region.rows.left() == 0 && names == named
                };
                let is_whole = self.regions.iter().all(is_whole);
                return is_whole.then_some(true).ok_or(FormatError::Damaged);
            };
            if event == Event::End {
                if stream.path() == REGIONS {
                    self.open = None;
                }
                continue;
            }
            // What begins is part of the path by now.
            let path = stream.path().get(..outside).unwrap_or_default();
            if let Some((region, inside)) = &self.open {
                let region = *region;
                match path.strip_prefix(&**inside) {
                    Some("") => {
                        if let Event::Numbers { name, numbers } = event
                            && &*name == "BlockStates"
                            && numbers.size == 8
                        {
                            self.begin_blocks(region, numbers.length, parts)?;
                            return Ok(false);
                        }
                    }
                    Some(list) if matches!(event, Event::Compound(_)) => match list {
                        "/BlockStatePalette" => {
                            let state = stream.compound(ENTITY)?;
                            self.name(region, &state, parts)?;
                        }
                        // Some other programs call them like the newer game does.
                        "/TileEntities" | "/BlockEntities" => {
                            let data = stream.compound(ENTITY)?;
                            self.block_entity(region, data, parts)?;
                        }
                        "/Entities" => {
                            let data = stream.compound(ENTITY)?;
                            self.entity(region, data, parts)?;
                        }
                        _ => {}
                    },
                    _ => {}
                }
            } else if path == REGIONS {
                self.entries = self.entries.saturating_add(1);
                if let Event::Compound(_) = event {
                    let place = |region: &Region| region.place;
                    let region = self.regions.binary_search_by_key(&self.entries, place);
                    let region = region.map_err(|_| FormatError::Damaged)?;
                    self.open = Some((region, stream.path().to_owned()));
                }
            }
        }
        Ok(false)
    }
}

impl Reading {
    fn name(
        &mut self,
        region: usize,
        state: &Compound,
        parts: &mut Parts,
    ) -> Result<(), FormatError> {
        let region = &mut self.regions[region];
        let [names, named] = &mut region.names;
        if named >= names {
            return Err(FormatError::Damaged);
        }
        let number = u32::from(region.first) + *named;
        *named += 1;
        parts.name_block(number.into(), &state_text(state)?)
    }

    fn begin_blocks(
        &mut self,
        region: usize,
        longs: u32,
        parts: &Parts,
    ) -> Result<(), FormatError> {
        let region = &self.regions[region];
        let numbers = Numbers::of(region.names[0]);
        let volume = region.rows.bounds().volume();
        if u64::from(longs) < numbers.longs(volume) {
            return Err(FormatError::Damaged);
        }
        // Regions that lie over each other could be endless work in a small box.
        self.volume = self.volume.saturating_add(volume);
        parts.allow(self.volume)?;
        self.numbers = Some(numbers);
        Ok(())
    }

    /// Reads the next blocks of the region that is open.
    fn read_blocks(&mut self, stream: &mut Source, parts: &mut Parts) -> Result<(), FormatError> {
        let (Some(mut numbers), Some((region, _))) = (self.numbers.take(), &self.open) else {
            return Err(FormatError::Damaged);
        };
        let region = &mut self.regions[*region];
        // As many blocks at once, whatever their bits.
        let piece = PIECE / 8 * numbers.bits as usize;
        let piece = piece.min(self.bytes.len());
        let count = stream.read(&mut self.bytes[..piece])?;
        if count == 0 {
            return Err(FormatError::Damaged);
        }
        self.unpacked.clear();
        numbers.unpack(&self.bytes[..count], &mut self.unpacked);
        // The last long has room for more.
        let left = usize::try_from(region.rows.left()).unwrap_or(usize::MAX);
        self.unpacked.truncate(left);
        let largest = self.unpacked.iter().max().copied().unwrap_or(0);
        if u32::from(largest) >= region.names[0] {
            return Err(FormatError::Damaged);
        }
        for number in &mut self.unpacked {
            *number += region.first;
        }
        parts.blocks.append_to(&mut region.rows, &self.unpacked)?;
        if region.rows.left() > 0 {
            self.numbers = Some(numbers);
        }
        Ok(())
    }

    /// Takes the data of a block. Its place is counted from the lowest corner of the region.
    fn block_entity(
        &self,
        region: usize,
        data: Compound,
        parts: &mut Parts,
    ) -> Result<(), FormatError> {
        let bounds = self.regions[region].rows.bounds();
        let mut at = [0; 3];
        for ((into, axis), size) in at.iter_mut().zip(["x", "y", "z"]).zip(bounds.size()) {
            let Some(&Tag::Int(place)) = data.get(axis) else {
                return Err(FormatError::Damaged);
            };
            let is_inside = u32::try_from(place).is_ok_and(|place| place < size);
            *into = is_inside.then_some(place).ok_or(FormatError::Damaged)?;
        }
        let at = bounds.min().offset(at);
        let from = self.corner;
        parts.block_entity([at.x - from.x, at.y - from.y, at.z - from.z], None, data)
    }

    /// Takes an entity. Its place is counted from the corner that the file names, but if it would
    /// stand outside then, and inside counted from the lowest corner, that is meant.
    fn entity(
        &self,
        region: usize,
        mut data: Compound,
        parts: &mut Parts,
    ) -> Result<(), FormatError> {
        let region = &self.regions[region];
        let bounds = region.rows.bounds();
        let [min, max, all] = [bounds.min(), bounds.max(), self.corner].map(point);
        let pos = data.remove("Pos").as_ref().and_then(three);
        let pos = pos.ok_or(FormatError::Damaged)?;
        let from = |corner: [f64; 3]| std::array::from_fn(|axis| corner[axis] + pos[axis]);
        // How far it is outside.
        let outside = |at: [f64; 3]| -> f64 {
            let along = |axis: usize| {
                let (low, high) = (min[axis] - at[axis], at[axis] - max[axis] - 1.0);
                low.max(high).max(0.0)
            };
            (0..3).map(along).sum()
        };
        let (named, lowest): ([f64; 3], _) = (from(point(region.corner)), from(min));
        let pos = if outside(lowest) < outside(named) {
            lowest
        } else {
            named
        };
        let pos = std::array::from_fn(|axis| pos[axis] - all[axis]);
        parts.entity(Some(pos), None, data)
    }
}

fn point(at: BlockPos) -> [f64; 3] {
    [at.x, at.y, at.z].map(f64::from)
}
