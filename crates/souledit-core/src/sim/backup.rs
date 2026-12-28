//! Writes the files of backups, in the forms of the game and of Soulshale.

use std::fmt::Write as _;
use std::io::Write;

use flate2::Compression;
use flate2::write::{DeflateEncoder, GzEncoder, ZlibEncoder};
use ruzstd::encoding::{CompressionLevel, compress_to_vec};
use twox_hash::XxHash3_64;

use crate::common::nbt::{Compound, Limits, Tag, parse, write_named};
use crate::common::pos::{ChunkPos, SECTION_BLOCKS};
use crate::common::state::StateTable;

const LIMITS: Limits = Limits::of_bytes(1 << 26);

/// A chunk of a backup.
#[derive(Clone, Debug, Default)]
pub struct BackupChunk {
    /// Where it is (x and z).
    pub at: [i32; 2],
    /// The version of the game's data.
    pub version: i32,
    /// Its sections, the lowest one first.
    pub sections: Vec<BackupSection>,
    /// The data of its block entities as text, with their places.
    pub block_entities: Vec<String>,
    /// The data of its entities as text, with their places. Only versions before 1.17 keep them
    /// here.
    pub entities: Vec<String>,
}

/// A section of it.
#[derive(Clone, Debug)]
pub struct BackupSection {
    /// Its height in sections.
    pub y: i32,
    /// Its states as text.
    pub palette: Vec<String>,
    /// Which one each block has.
    pub blocks: Vec<u16>,
    /// The biome of all its blocks.
    pub biome: String,
}

impl BackupSection {
    /// One whose blocks take turns with some states.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a mistake here fails every test"
    )]
    pub fn of(y: i32, palette: &[&str], biome: &str) -> Self {
        let count = palette.len() as u16;
        Self {
            y,
            palette: palette.iter().map(|&text| text.to_owned()).collect(),
            blocks: (0..SECTION_BLOCKS as u16).map(|at| at % count).collect(),
            biome: biome.to_owned(),
        }
    }
}

fn compound(entries: Vec<(&str, Tag)>) -> Compound {
    entries
        .into_iter()
        .map(|(name, tag)| (name.into(), tag))
        .collect()
}

fn text(text: &str) -> Tag {
    Tag::String(text.to_owned())
}

#[allow(clippy::unwrap_used, reason = "a mistake here fails every test")]
fn list(texts: &[String]) -> Tag {
    Tag::List(
        texts
            .iter()
            .map(|text| parse(text, LIMITS).unwrap())
            .collect(),
    )
}

/// A state as the game has it in a palette.
fn state(state: &str) -> Tag {
    let (name, properties) = state.split_once('[').unwrap_or((state, ""));
    let mut entries = vec![("Name", text(name))];
    let properties = properties.trim_end_matches(']').split(',');
    let properties = properties.filter_map(|property| property.split_once('='));
    let properties: Vec<_> = properties
        .map(|(name, value)| (name, text(value)))
        .collect();
    if !properties.is_empty() {
        entries.push(("Properties", Tag::Compound(compound(properties))));
    }
    Tag::Compound(compound(entries))
}

/// Packs numbers into words, each whole in one or, before 1.16, across them.
#[allow(clippy::unwrap_used, reason = "a mistake here fails every test")]
fn packed(numbers: &[u16], bits: u32, is_dense: bool) -> Vec<u64> {
    let mut words = Vec::new();
    let mut used = 64;
    for &number in numbers {
        let number = u64::from(number);
        if used + bits > 64 && !(is_dense && used < 64) {
            words.push(0);
            used = 0;
        }
        *words.last_mut().unwrap() |= number << used;
        used += bits;
        if used > 64 {
            used -= 64;
            words.push(number >> (bits - used));
        }
    }
    words
}

fn bits_for(count: usize) -> u32 {
    (count - 1).bit_width()
}

/// NBT as it stands in region files.
#[allow(clippy::unwrap_used, reason = "a mistake here fails every test")]
fn nbt(root: Vec<(&str, Tag)>) -> Vec<u8> {
    let mut out = Vec::new();
    write_named("", &compound(root), &mut out).unwrap();
    out
}

impl BackupChunk {
    /// The place as positions have it.
    pub const fn pos(&self) -> ChunkPos {
        ChunkPos::new(self.at[0], self.at[1])
    }

    /// The chunk in the form of the game.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a mistake here fails every test"
    )]
    pub fn anvil(&self) -> Vec<u8> {
        let is_flat = self.version >= 2844;
        let longs =
            |words: Vec<u64>| Tag::LongArray(words.into_iter().map(u64::cast_signed).collect());
        let sections = self.sections.iter().map(|section| {
            let palette = Tag::List(section.palette.iter().map(|text| state(text)).collect());
            let bits = bits_for(section.palette.len()).max(4);
            let data = longs(packed(&section.blocks, bits, self.version < 2529));
            let y = Tag::Byte(section.y as i8);
            Tag::Compound(compound(if is_flat {
                let states = vec![("palette", palette), ("data", data)];
                let biomes = vec![("palette", Tag::List(vec![text(&section.biome)]))];
                vec![
                    ("Y", y),
                    ("block_states", Tag::Compound(compound(states))),
                    ("biomes", Tag::Compound(compound(biomes))),
                ]
            } else {
                vec![("Y", y), ("Palette", palette), ("BlockStates", data)]
            }))
        });
        let sections = Tag::List(sections.collect());
        let mut content = vec![
            ("xPos", Tag::Int(self.at[0])),
            ("zPos", Tag::Int(self.at[1])),
            (
                "Status",
                text(if is_flat { "minecraft:full" } else { "full" }),
            ),
        ];
        let version = ("DataVersion", Tag::Int(self.version));
        if is_flat {
            content.push(version);
            content.push(("sections", sections));
            content.push(("block_entities", list(&self.block_entities)));
            return nbt(content);
        }
        content.push(("Sections", sections));
        content.push(("TileEntities", list(&self.block_entities)));
        content.push(("Entities", list(&self.entities)));
        nbt(vec![version, ("Level", Tag::Compound(compound(content)))])
    }

    /// Its entities as the file for them has them since 1.17.
    pub fn entities(&self) -> Vec<u8> {
        nbt(vec![
            ("DataVersion", Tag::Int(self.version)),
            ("Position", Tag::IntArray(self.at.to_vec())),
            ("Entities", list(&self.entities)),
        ])
    }

    /// The chunk in the form of Soulshale, with the numbers that the states have in a table.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::panic,
        clippy::unwrap_used,
        reason = "a mistake here fails every test"
    )]
    pub fn own(&self, states: &StateTable) -> Vec<u8> {
        let mut out = vec![3, 9, 0];
        out.extend(self.version.to_le_bytes());
        out.extend(self.at.iter().flat_map(|at| at.to_le_bytes()));
        out.extend(self.sections[0].y.to_le_bytes());
        out.extend((self.sections.len() as u16).to_le_bytes());
        // How long somebody was there, when it was saved, and no maps of heights.
        out.extend([0; 17]);
        let mut biomes: Vec<_> = self.sections.iter().map(|section| &section.biome).collect();
        biomes.dedup();
        out.extend((biomes.len() as u16).to_le_bytes());
        for (number, name) in (0_u16..).zip(&biomes) {
            out.extend(number.to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(name.as_bytes());
        }
        for section in &self.sections {
            let palette = section
                .palette
                .iter()
                .map(|text| states.parse(text).unwrap().get());
            if section.palette.len() == 1 {
                out.push(0);
                palette.for_each(|number| varint(&mut out, number));
            } else {
                let bits = bits_for(section.palette.len()).max(4);
                out.push(bits as u8);
                varint(&mut out, section.palette.len() as u16);
                palette.for_each(|number| varint(&mut out, number));
                let words = packed(&section.blocks, bits, false);
                out.extend(words.iter().flat_map(|word| word.to_be_bytes()));
            }
            let biome = biomes
                .iter()
                .position(|name| **name == section.biome)
                .unwrap();
            out.push(0);
            varint(&mut out, biome as u16);
        }
        // No other biomes, and no light.
        out.resize(out.len() + 1 + 2 * (self.sections.len() + 2), 0);
        out.extend((self.block_entities.len() as u32).to_le_bytes());
        for entity in &self.block_entities {
            let Tag::Compound(data) = parse(entity, LIMITS).unwrap() else {
                panic!("no data: {entity}");
            };
            for axis in ["x", "y", "z"] {
                let Some(Tag::Int(at)) = data.get(axis) else {
                    panic!("no place: {entity}");
                };
                out.extend(at.to_le_bytes());
            }
            out.extend([0xff; 2]);
            let mut bytes = Vec::new();
            write_named("", &data, &mut bytes).unwrap();
            // In this form a compound has no name.
            bytes.drain(1..3);
            out.extend((bytes.len() as u32).to_le_bytes());
            out.extend(bytes);
        }
        out
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a mistake here fails every test"
)]
fn varint(out: &mut Vec<u8>, mut number: u16) {
    while number >= 128 {
        out.push(number as u8 | 128);
        number >>= 7;
    }
    out.push(number as u8);
}

/// A chunk from before Minecraft 1.13 in the form of the game. Of its section 0 the `blocks` have a
/// kind and a data value, at the places they are named with; the rest is air. All is a
/// desert. Versions before 1.9 had no number, that is 0.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a mistake here fails every test"
)]
pub fn numbered_chunk(
    at: [i32; 2],
    version: i32,
    blocks: &[(usize, u16, u8)],
    block_entities: &[String],
    entities: &[String],
) -> Vec<u8> {
    let mut kinds = vec![0; SECTION_BLOCKS];
    let [mut data, mut high] = [(); 2].map(|()| vec![0_u8; SECTION_BLOCKS / 2]);
    for &(place, kind, value) in blocks {
        kinds[place] = (kind as u8).cast_signed();
        data[place / 2] |= value << (place % 2 * 4);
        high[place / 2] |= ((kind >> 8) as u8) << (place % 2 * 4);
    }
    let halves = |bytes: Vec<u8>| Tag::ByteArray(bytes.into_iter().map(u8::cast_signed).collect());
    let section = compound(vec![
        ("Y", Tag::Byte(0)),
        ("Blocks", Tag::ByteArray(kinds)),
        ("Data", halves(data)),
        ("Add", halves(high)),
    ]);
    let level = compound(vec![
        ("xPos", Tag::Int(at[0])),
        ("zPos", Tag::Int(at[1])),
        ("TerrainPopulated", Tag::Byte(1)),
        ("Biomes", Tag::ByteArray(vec![2; 256])),
        ("Sections", Tag::List(vec![Tag::Compound(section)])),
        ("TileEntities", list(block_entities)),
        ("Entities", list(entities)),
    ]);
    let mut chunk = vec![("Level", Tag::Compound(level))];
    if version != 0 {
        chunk.push(("DataVersion", Tag::Int(version)));
    }
    nbt(chunk)
}

/// The list that names the states of a table for chunks of Soulshale, packed.
#[allow(clippy::unwrap_used, reason = "a mistake here fails every test")]
pub fn state_list(states: &StateTable) -> Vec<u8> {
    let mut list = "[block_states]\n".to_owned();
    for state in states.states() {
        writeln!(list, "{}", states.text(state)).unwrap();
    }
    list += "[blocks]\nminecraft:air\n";
    zstd(list.as_bytes())
}

fn zstd(bytes: &[u8]) -> Vec<u8> {
    compress_to_vec(bytes, CompressionLevel::Fastest)
}

#[allow(clippy::cast_sign_loss, reason = "a mistake here fails every test")]
fn slot(at: ChunkPos) -> usize {
    (at.z.rem_euclid(32) * 32 + at.x.rem_euclid(32)) as usize
}

/// A region file of the game. `packing` is the number of the way its chunks are packed: 1 to 4.
#[allow(
    clippy::cast_possible_truncation,
    clippy::unwrap_used,
    reason = "a mistake here fails every test"
)]
pub fn anvil_region(chunks: &[(ChunkPos, Vec<u8>)], packing: u8) -> Vec<u8> {
    let mut file = vec![0; 8192];
    for (at, chunk) in chunks {
        let record = match packing {
            1 => gzip(chunk),
            2 => {
                let mut out = ZlibEncoder::new(Vec::new(), Compression::fast());
                out.write_all(chunk).unwrap();
                out.finish().unwrap()
            }
            4 => lz4(chunk),
            _ => chunk.clone(),
        };
        let sector = file.len() / 4096;
        file.extend((record.len() as u32 + 1).to_be_bytes());
        file.push(packing);
        file.extend(record);
        file.resize(file.len().next_multiple_of(4096), 0);
        let count = file.len() / 4096 - sector;
        let entry = (sector << 8 | count) as u32;
        let slot = slot(*at) * 4;
        file[slot..slot + 4].copy_from_slice(&entry.to_be_bytes());
    }
    file
}

/// Blocks of at most 64 KiB with an empty one behind them.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a mistake here fails every test"
)]
fn lz4(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for block in bytes.chunks(1 << 16).chain([&[][..]]) {
        let packed = lz4_flex::block::compress(block);
        let (method, packed) = if packed.len() < block.len() {
            (0x20, &packed[..])
        } else {
            (0x10, block)
        };
        out.extend(b"LZ4Block");
        out.push(method | 6);
        out.extend((packed.len() as u32).to_le_bytes());
        out.extend((block.len() as u32).to_le_bytes());
        out.extend([0; 4]);
        out.extend(packed);
    }
    out
}

/// A region file of Soulshale, which begins like those up to 0.1.0-beta.39 if it `is_old`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a mistake here fails every test"
)]
pub fn own_region(chunks: &[(ChunkPos, Vec<u8>)], is_old: bool) -> Vec<u8> {
    const LIST: usize = 1024 * 24;
    const SPACE: usize = (16 + LIST).next_multiple_of(256);
    let mut file = if is_old { b"VWR" } else { b"SWR" }.to_vec();
    file.extend(b"\x01\x01\0\0\0");
    file.resize(4096 + 2 * SPACE, 0);
    let mut list = vec![0; LIST];
    for (at, chunk) in chunks {
        let record = zstd(chunk);
        let slot = slot(*at) * 24;
        let entry = &mut list[slot..slot + 24];
        entry[..6].copy_from_slice(&(file.len() as u64).to_le_bytes()[..6]);
        entry[6..10].copy_from_slice(&(record.len() as u32).to_le_bytes());
        entry[10..14].copy_from_slice(&(chunk.len() as u32).to_le_bytes());
        let checksum = XxHash3_64::oneshot(&record) as u32;
        entry[18..22].copy_from_slice(&checksum.to_le_bytes());
        file.extend(record);
    }
    // The second copy is the newer one.
    let start = 4096 + SPACE;
    file[start..start + 8].copy_from_slice(&2_u64.to_le_bytes());
    let checksum = XxHash3_64::oneshot_with_seed(2, &list) as u32;
    file[start + 8..start + 12].copy_from_slice(&checksum.to_le_bytes());
    file[start + 16..start + 16 + LIST].copy_from_slice(&list);
    file
}

#[allow(clippy::unwrap_used, reason = "a mistake here fails every test")]
fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut out = GzEncoder::new(Vec::new(), Compression::fast());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

/// A zip file with these files, packed or not.
#[allow(
    clippy::cast_possible_truncation,
    clippy::unwrap_used,
    reason = "a mistake here fails every test"
)]
pub fn zip(files: &[(&str, &[u8])], is_packed: bool) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let content = if is_packed {
            let mut out = DeflateEncoder::new(Vec::new(), Compression::fast());
            out.write_all(bytes).unwrap();
            out.finish().unwrap()
        } else {
            bytes.to_vec()
        };
        let start = out.len() as u32;
        // The version, how it is packed, its time, a checksum nobody reads, and the lengths.
        let mut about = vec![20, 0, 0, 0, if is_packed { 8 } else { 0 }, 0];
        about.extend([0; 8]);
        about.extend((content.len() as u32).to_le_bytes());
        about.extend((bytes.len() as u32).to_le_bytes());
        about.extend((name.len() as u16).to_le_bytes());
        about.extend([0; 2]);
        out.extend(b"PK\x03\x04");
        out.extend(&about);
        out.extend(name.as_bytes());
        out.extend(content);
        list.extend(b"PK\x01\x02\x14\0");
        list.extend(&about);
        list.extend([0; 10]);
        list.extend(start.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    let count = (files.len() as u16).to_le_bytes();
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([count, count].concat());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0; 2]);
    out
}

/// A tar file with these files, packed with gzip or not.
pub fn tar(files: &[(&str, &[u8])], is_packed: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, bytes) in files {
        let mut head = [0; 512];
        head[..name.len()].copy_from_slice(name.as_bytes());
        let length = format!("{:011o}", bytes.len());
        head[124..135].copy_from_slice(length.as_bytes());
        head[156] = b'0';
        head[257..263].copy_from_slice(b"ustar\0");
        head[148..156].fill(b' ');
        let sum: u32 = head.iter().map(|&byte| u32::from(byte)).sum();
        head[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        out.extend(head);
        out.extend(*bytes);
        out.resize(out.len().next_multiple_of(512), 0);
    }
    out.resize(out.len() + 1024, 0);
    if is_packed { gzip(&out) } else { out }
}
