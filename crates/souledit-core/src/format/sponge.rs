//! The Sponge schematic format in its three versions, after its public specification
//! (`SpongePowered/Schematic-Specification`).
//!
//! Blocks are numbers of a palette of block states, first along x, then z, then y, each number in
//! as many bytes of 7 bits as it needs. Where a building was copied stands in values that editors
//! have agreed on: `WEOffsetX` and so on in version 2, `WorldEdit/Origin` in version 3.

use super::filling::Filling;
use super::load::Source;
use super::parts::{Header, Parts};
use super::save::Out;
use super::view::{Numbering, View, count_one};
use super::{Format, FormatError, Outline, PIECE, Reads, Writer, Writes};
use crate::common::biome::BiomeId;
use crate::common::nbt::{Compound, Event, Limits, Tag};
use crate::common::pos::BlockIndex;
use crate::common::section::PackedContent;
use crate::common::state::{DataVersion, StateId};
use crate::entity::{doubles, three};
use crate::world::Entity;

/// Version 3: biomes for each block.
pub const V3: Format = Format {
    names: &["sponge.3", "sponge", "schem"],
    extension: "schem",
    keeps_biomes: true,
    keeps_entities: true,
    recognises: |outline| outline.number("Schematic/Version") == Some(3),
    read: |outline| {
        let offset = outline.three("Schematic/Offset").unwrap_or_default();
        let origin = outline.three("Schematic/Metadata/WorldEdit/Origin");
        let corner = origin.map_or(offset, |origin| {
            std::array::from_fn(|axis| origin[axis].saturating_add(offset[axis]))
        });
        header(outline, "Schematic/", &PATHS_3, corner, offset)
    },
    write: Some(Writer {
        root: "",
        begin: |view| Ok(Box::new(Writing::new(view, &PATHS_3)?)),
    }),
};

/// Version 2: biomes for each column.
pub const V2: Format = Format {
    names: &["sponge.2"],
    extension: "schem",
    keeps_biomes: true,
    keeps_entities: true,
    recognises: |outline| outline.number("Version") == Some(2) && outline.has("BlockData"),
    read: read_flat,
    write: Some(Writer {
        root: "Schematic",
        begin: |view| Ok(Box::new(Writing::new(view, &PATHS_2)?)),
    }),
};

/// Version 1: without biomes, entities and the version of the game.
pub const V1: Format = Format {
    names: &["sponge.1"],
    extension: "schem",
    keeps_biomes: false,
    keeps_entities: false,
    recognises: |outline| outline.number("Version") == Some(1) && outline.has("BlockData"),
    read: read_flat,
    write: None,
};

/// The version of the game that files of version 1 come from, which do not name it: 1.13.2.
const UNNAMED_VERSION: i32 = 1631;
/// A block entity may take so much memory while it is read.
const ENTITY: Limits = Limits::of_bytes(16 << 20);

/// Where things stand in a file.
#[derive(Debug)]
struct Paths {
    /// The container of the blocks, and the one of its palette.
    palette: &'static str,
    data: &'static str,
    /// The lists of block entities; version 1 has another name for them.
    block_entities: [&'static str; 2],
    entities: &'static str,
    biome_palette: &'static str,
    biome_data: &'static str,
    /// Whether there is one biome for each column.
    flat_biomes: bool,
}

const PATHS_3: Paths = Paths {
    palette: "Schematic/Blocks/Palette",
    data: "Schematic/Blocks/Data",
    block_entities: ["Schematic/Blocks/BlockEntities", "-"],
    entities: "Schematic/Entities",
    biome_palette: "Schematic/Biomes/Palette",
    biome_data: "Schematic/Biomes/Data",
    flat_biomes: false,
};

const PATHS_2: Paths = Paths {
    palette: "Palette",
    data: "BlockData",
    block_entities: ["BlockEntities", "TileEntities"],
    entities: "Entities",
    biome_palette: "BiomePalette",
    biome_data: "BiomeData",
    flat_biomes: true,
};

fn read_flat(outline: &Outline) -> Result<Header, FormatError> {
    let corner = outline.three("Offset").unwrap_or_default();
    let offset = ["X", "Y", "Z"].map(|axis| outline.int(&format!("Metadata/WEOffset{axis}")));
    header(
        outline,
        "",
        &PATHS_2,
        corner,
        offset.map(Option::unwrap_or_default),
    )
}

fn header(
    outline: &Outline,
    within: &str,
    paths: &'static Paths,
    corner: [i32; 3],
    offset: [i32; 3],
) -> Result<Header, FormatError> {
    let mut size = [0; 3];
    for (into, name) in size.iter_mut().zip(["Width", "Height", "Length"]) {
        let number = outline.number(&format!("{within}{name}"));
        // The format has 16 bits without a sign, NBT has them with one.
        let number = number.map(|n| if n < 0 { n + (1 << 16) } else { n });
        let number = number.and_then(|n| u16::try_from(n).ok());
        *into = number
            .filter(|&n| n > 0)
            .ok_or(FormatError::Damaged)?
            .into();
    }
    let version = outline.int(&format!("{within}DataVersion"));
    if !outline.has(paths.data) {
        return Err(FormatError::NoBlocks);
    }
    Ok(Header {
        size,
        corner,
        offset,
        version: DataVersion(version.unwrap_or(UNNAMED_VERSION)),
        has_numbers: false,
        entities: outline.length(&format!("{within}Entities")),
        is_relative: false,
        content: Box::new(Reading {
            paths,
            data: None,
            bytes: vec![0; PIECE],
            numbers: Vec::new(),
        }),
    })
}

/// Reads the content of a file.
#[derive(Debug)]
struct Reading {
    paths: &'static Paths,
    /// The array that is being read.
    data: Option<Data>,
    bytes: Vec<u8>,
    numbers: Vec<u16>,
}

#[derive(Debug)]
struct Data {
    is_biomes: bool,
    /// The number whose bytes have begun, and how many bits of it there are.
    begun: (u32, u32),
}

impl Reading {
    /// Reads the next numbers of the array; `true` at its end.
    fn read_data(&mut self, stream: &mut Source, parts: &mut Parts) -> Result<bool, FormatError> {
        let Some(data) = &mut self.data else {
            return Ok(true);
        };
        let into: &mut Filling = if data.is_biomes {
            parts.biomes(self.paths.flat_biomes)?
        } else {
            &mut parts.blocks
        };
        let count = stream.read(&mut self.bytes)?;
        if count == 0 {
            return if into.is_whole() && data.begun.1 == 0 {
                Ok(true)
            } else {
                Err(FormatError::Damaged)
            };
        }
        self.numbers.clear();
        let (mut number, mut bits) = data.begun;
        for &byte in &self.bytes[..count] {
            // Longer numbers than those of 21 bits cannot name anything here.
            if bits > 14 {
                return Err(FormatError::Damaged);
            }
            number |= u32::from(byte & 0x7f) << bits;
            bits += 7;
            if byte & 0x80 == 0 {
                let whole = u16::try_from(number).ok().filter(|&n| n < u16::MAX);
                self.numbers.push(whole.ok_or(FormatError::Damaged)?);
                (number, bits) = (0, 0);
            }
        }
        data.begun = (number, bits);
        into.append(&self.numbers)?;
        Ok(false)
    }
}

impl Reads for Reading {
    fn step(&mut self, stream: &mut Source, parts: &mut Parts) -> Result<bool, FormatError> {
        if self.data.is_some() {
            if self.read_data(stream, parts)? {
                self.data = None;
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
                // Both were there in the outline, but one file can become another meanwhile.
                let is_whole = parts.blocks.is_whole();
                return is_whole.then_some(true).ok_or(FormatError::Damaged);
            };
            let path = stream.path();
            match event {
                Event::Value(name, Tag::Int(number)) if path == self.paths.palette => {
                    parts.name_block(number.into(), &name)?;
                }
                Event::Value(name, Tag::Int(number)) if path == self.paths.biome_palette => {
                    parts.name_biome(number.into(), &name)?;
                }
                Event::Numbers { name, numbers } if numbers.size == 1 => {
                    let is = |full: &str| {
                        let within = full.strip_suffix(&*name).unwrap_or("-");
                        within.trim_end_matches('/') == path && !name.is_empty()
                    };
                    let is_biomes = is(self.paths.biome_data);
                    if is_biomes || is(self.paths.data) {
                        self.data = Some(Data {
                            is_biomes,
                            begun: (0, 0),
                        });
                        return Ok(false);
                    }
                }
                Event::Compound(_)
                    if path
                        .get(..outside)
                        .is_some_and(|p| self.paths.block_entities.contains(&p)) =>
                {
                    let entity = stream.compound(ENTITY)?;
                    take_block_entity(entity, parts)?;
                }
                Event::Compound(_) if path.get(..outside) == Some(self.paths.entities) => {
                    let mut entity = stream.compound(ENTITY)?;
                    let pos = entity.remove("Pos").as_ref().and_then(three);
                    let (id, data) = id_and_data(entity);
                    parts.entity(pos, id, data)?;
                }
                _ => {}
            }
        }
        Ok(false)
    }
}

/// Takes an entry of the list of block entities.
fn take_block_entity(mut entity: Compound, parts: &mut Parts) -> Result<(), FormatError> {
    let at = match entity.remove("Pos") {
        Some(Tag::IntArray(at)) => <[i32; 3]>::try_from(at).ok(),
        _ => None,
    };
    let (id, data) = id_and_data(entity);
    parts.block_entity(at.ok_or(FormatError::Damaged)?, id, data)
}

/// The type and the data of an entity or block entity without its place. In version 3 the data
/// stands in a compound of its own, before that next to the type.
fn id_and_data(mut entity: Compound) -> (Option<Tag>, Compound) {
    let id = entity.remove("Id");
    entity.remove("ContentVersion");
    let data = match entity.remove("Data") {
        Some(Tag::Compound(data)) if entity.is_empty() => data,
        Some(other) => {
            entity.insert("Data", other);
            entity
        }
        None => entity,
    };
    (id, data)
}

/// Writes the content of a file.
#[derive(Debug)]
struct Writing {
    paths: &'static Paths,
    blocks: Numbering,
    /// How many blocks have each biome, then their numbers.
    biome_counts: Vec<u64>,
    biomes: Option<Numbering>,
    stage: Stage,
    /// Those still to be written, the next one last.
    entities: Vec<Entity>,
    /// The block or section to go on with.
    next: u64,
    bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    CountBiomes,
    Head,
    Blocks,
    BlockEntitiesHead,
    BlockEntities,
    BiomesHead,
    Biomes,
    EntitiesHead,
    Entities,
    End,
}

impl Writing {
    fn new(view: &View, paths: &'static Paths) -> Result<Self, FormatError> {
        if view.size.iter().any(|&size| size > u16::MAX.into()) {
            return Err(FormatError::NoRoom);
        }
        // What was not copied is not pasted either, here and in other editors.
        let void = view.states.parse("structure_void").ok();
        let blocks = view.numbering(Some(void.unwrap_or(StateId::KEEP)))?;
        if blocks.values.contains(&StateId::KEEP.get()) {
            return Err(FormatError::NoRoom);
        }
        let has_biomes = view.content()?.has_biomes();
        Ok(Self {
            paths,
            blocks,
            biome_counts: vec![0; view.biomes.names().len() + 1],
            biomes: None,
            stage: if has_biomes {
                Stage::CountBiomes
            } else {
                Stage::Head
            },
            entities: Vec::new(),
            next: 0,
            bytes: Vec::new(),
        })
    }

    /// Goes along the next blocks in the order of the file; `true` when there are no more.
    fn go_on(
        next: &mut u64,
        view: &View,
        height: u32,
        mut see: impl FnMut(Option<&PackedContent>, BlockIndex),
    ) -> Result<bool, FormatError> {
        let [width, _, length] = view.size.map(u64::from);
        let volume = width * length * u64::from(height);
        let mut left = PIECE as u64;
        while left > 0 && *next < volume {
            let (row, x) = (*next / width, *next % width);
            let count = left.min(width - x);
            // All smaller than the sizes, which have 16 bits.
            let [y, z, x, end] = [row / length, row % length, x, x + count]
                .map(|n| u32::try_from(n).unwrap_or(u32::MAX));
            view.row([y, z], x..end, &mut see)?;
            *next += count;
            left -= count;
        }
        Ok(*next >= volume)
    }

    fn head(&self, view: &View, out: &mut Out) -> Result<(), FormatError> {
        let origin = view.origin();
        let offset = view.offset.to_vec();
        let corner = vec![view.corner.x, view.corner.y, view.corner.z];
        let mut metadata = Compound::new();
        metadata.insert("Date", Tag::Long(view.time_ms));
        if self.paths.flat_biomes {
            for (axis, &steps) in ["X", "Y", "Z"].into_iter().zip(&offset) {
                metadata.insert(format!("WEOffset{axis}"), Tag::Int(steps));
            }
        } else {
            out.compound("Schematic")?;
            let origin = Tag::IntArray(vec![origin.x, origin.y, origin.z]);
            let place = Compound::from_iter([("Origin".into(), origin)]);
            metadata.insert("WorldEdit", Tag::Compound(place));
        }
        out.value(
            "Version",
            &Tag::Int(if self.paths.flat_biomes { 2 } else { 3 }),
        )?;
        let version = view.states.data_version().0;
        out.value("DataVersion", &Tag::Int(version))?;
        out.value("Metadata", &Tag::Compound(metadata))?;
        for (name, size) in ["Width", "Height", "Length"].into_iter().zip(view.size) {
            let size = u16::try_from(size).map_err(|_| FormatError::NoRoom)?;
            out.value(name, &Tag::Short(size.cast_signed()))?;
        }
        let offset = if self.paths.flat_biomes {
            corner
        } else {
            offset
        };
        out.value("Offset", &Tag::IntArray(offset))?;

        if !self.paths.flat_biomes {
            out.compound("Blocks")?;
        }
        let text = |number| {
            let state = StateId::new(u32::from(number)).unwrap_or(StateId::KEEP);
            view.states.text(state).to_string()
        };
        self.palette(&self.blocks, "Palette", text, out)?;
        let name = last(self.paths.data);
        out.bytes(name, length(&self.blocks)?)?;
        Ok(())
    }

    fn palette(
        &self,
        numbering: &Numbering,
        name: &str,
        text: impl Fn(u16) -> String,
        out: &mut Out,
    ) -> Result<(), FormatError> {
        let count = i32::try_from(numbering.values.len()).unwrap_or(i32::MAX);
        if self.paths.flat_biomes {
            out.value(&format!("{name}Max"), &Tag::Int(count))?;
        }
        out.compound(name)?;
        for (number, &value) in (0..).zip(&numbering.values) {
            out.value(&text(value), &Tag::Int(number))?;
        }
        out.end()?;
        Ok(())
    }

    fn entity(
        &self,
        at: &Tag,
        data: &crate::common::nbt::EncodedCompound,
        out: &mut Out,
    ) -> Result<(), FormatError> {
        let mut data = data.decode(ENTITY)?;
        out.value("Pos", at)?;
        if let Some(id) = data.remove("id") {
            out.value("Id", &id)?;
        }
        if self.paths.flat_biomes {
            for taken in ["Pos", "Id"] {
                data.remove(taken);
            }
            out.rest(&data)?;
        } else {
            out.value("Data", &Tag::Compound(data))?;
            out.end()?;
        }
        Ok(())
    }
}

impl Writes for Writing {
    fn step(&mut self, view: &View, out: &mut Out) -> Result<bool, FormatError> {
        let height = if self.paths.flat_biomes {
            1
        } else {
            view.size[1]
        };
        self.stage = match self.stage {
            Stage::CountBiomes => {
                let counts = &mut self.biome_counts;
                let is_over = Self::go_on(&mut self.next, view, height, |section, block| {
                    count_one(counts, View::biome(section, block).get(), 1);
                })?;
                if !is_over {
                    return Ok(false);
                }
                self.next = 0;
                let known = &counts[..counts.len() - 1];
                let most = (0..).zip(known).max_by_key(|&(_, count)| count);
                // Where no biome is known, the most frequent one is as good as any.
                let instead = most
                    .filter(|&(_, &count)| count > 0)
                    .map(|(biome, _)| biome);
                self.biomes = instead.map(|instead: u16| {
                    Numbering::new(counts.iter().copied(), |biome| biome.unwrap_or(instead))
                });
                Stage::Head
            }
            Stage::Head => {
                self.head(view, out)?;
                Stage::Blocks
            }
            Stage::Blocks => {
                self.bytes.clear();
                let (bytes, numbers) = (&mut self.bytes, &self.blocks);
                let is_over = Self::go_on(&mut self.next, view, view.size[1], |section, block| {
                    let state = section.map_or(StateId::KEEP, |s| s.blocks.get(block));
                    put(numbers.of(state.get()), bytes);
                })?;
                out.raw(&self.bytes)?;
                if !is_over {
                    return Ok(false);
                }
                self.next = 0;
                Stage::BlockEntitiesHead
            }
            Stage::BlockEntitiesHead => {
                let count = view.content()?.block_entities();
                let count = usize::try_from(count).map_err(|_| FormatError::NoRoom)?;
                out.compounds("BlockEntities", count)?;
                Stage::BlockEntities
            }
            Stage::BlockEntities => {
                for _ in 0..super::SECTIONS {
                    let number = usize::try_from(self.next).unwrap_or(usize::MAX);
                    if number >= view.sections() {
                        self.next = 0;
                        if !self.paths.flat_biomes {
                            out.end()?;
                        }
                        self.stage = Stage::BiomesHead;
                        return Ok(false);
                    }
                    self.next += 1;
                    let Some(section) = view.section(number)? else {
                        continue;
                    };
                    for (at, data) in view.block_entities(section) {
                        self.entity(&Tag::IntArray(at.to_vec()), &data, out)?;
                    }
                }
                return Ok(false);
            }
            Stage::BiomesHead => {
                let Some(biomes) = &self.biomes else {
                    self.stage = Stage::EntitiesHead;
                    return Ok(false);
                };
                if !self.paths.flat_biomes {
                    out.compound("Biomes")?;
                }
                let text = |number: u16| {
                    let biome = BiomeId::new(number.into()).unwrap_or(BiomeId::KEEP);
                    view.biomes.name(biome).unwrap_or_default().to_owned()
                };
                self.palette(biomes, last(self.paths.biome_palette), text, out)?;
                out.bytes(last(self.paths.biome_data), length(biomes)?)?;
                Stage::Biomes
            }
            Stage::Biomes => {
                self.bytes.clear();
                let bytes = &mut self.bytes;
                let Some(numbers) = &self.biomes else {
                    self.stage = Stage::EntitiesHead;
                    return Ok(false);
                };
                let is_over = Self::go_on(&mut self.next, view, height, |section, block| {
                    put(numbers.of(View::biome(section, block).get()), bytes);
                })?;
                out.raw(&self.bytes)?;
                if !is_over {
                    return Ok(false);
                }
                if !self.paths.flat_biomes {
                    out.end()?;
                }
                Stage::EntitiesHead
            }
            Stage::EntitiesHead => {
                self.entities = view.entities()?;
                self.entities.reverse();
                if self.entities.is_empty() {
                    Stage::End
                } else {
                    out.compounds("Entities", self.entities.len())?;
                    Stage::Entities
                }
            }
            Stage::Entities => {
                for _ in 0..super::ENTITIES {
                    let Some(entity) = self.entities.pop() else {
                        self.stage = Stage::End;
                        return Ok(false);
                    };
                    self.entity(&doubles(entity.pos), &entity.data, out)?;
                }
                return Ok(false);
            }
            Stage::End => {
                if !self.paths.flat_biomes {
                    out.end()?;
                }
                return Ok(true);
            }
        };
        Ok(false)
    }
}

/// Appends a number, 7 bits per byte, the lowest first.
#[allow(clippy::cast_possible_truncation, reason = "takes 7 of the 16 bits")]
fn put(mut number: u16, bytes: &mut Vec<u8>) {
    while number > 0x7f {
        bytes.push(number as u8 | 0x80);
        number >>= 7;
    }
    bytes.push(number as u8);
}

/// The bytes that all numbers take together.
fn length(numbering: &Numbering) -> Result<usize, FormatError> {
    let mut length = 0;
    for (number, count) in (0_u32..).zip(&numbering.counts) {
        let bytes = match number {
            0..=0x7f => 1,
            0x80..=0x3fff => 2,
            _ => 3,
        };
        length += count * bytes;
    }
    // An array has a length with 31 bits.
    let length = i32::try_from(length).map_err(|_| FormatError::NoRoom)?;
    usize::try_from(length).map_err(|_| FormatError::NoRoom)
}

/// The last name of a path.
fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
