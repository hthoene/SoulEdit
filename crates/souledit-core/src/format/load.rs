//! From a file to a clipboard.

use std::fmt;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::sync::Arc;

use flate2::read::GzDecoder;

use super::numbered::Naming;
use super::parts::{Bounds, Header, Packing, Parts};
use super::upgrading::Upgrading;
use super::{FORMATS, Format, FormatError, Outline};
use crate::clipboard::{Clipboard, Room};
use crate::common::biome::BiomeTable;
use crate::common::nbt::Stream;
use crate::common::pos::{BlockBox, BlockPos};
use crate::common::state::StateTable;
use crate::upgrade::Upgraders;

/// No file is larger once it is unpacked. Bounds the time that a hostile one takes.
pub const MOST_UNPACKED: u64 = 1 << 33;
/// The bytes kept unpacked.
const BUFFER: usize = 1 << 15;

/// A file that is read twice.
pub trait SchematicFile: Read + Seek + Send {}

impl<F: Read + Seek + Send> SchematicFile for F {}

/// Where the content of a file comes from.
pub type Source = Stream<BufReader<GzDecoder<Box<dyn SchematicFile>>>>;

/// What to load.
pub struct LoadOrder {
    /// The file.
    pub file: Box<dyn SchematicFile>,
    /// The only format it may have.
    pub format: Option<&'static Format>,
    /// The block states of this server.
    pub states: Arc<StateTable>,
    /// Its biomes.
    pub biomes: Arc<BiomeTable>,
    /// Where the clipboard goes, and what of the file has to wait.
    pub room: Room,
    /// The most bytes of the file once it is unpacked, at most [`MOST_UNPACKED`].
    pub max_unpacked: u64,
    /// The largest volume.
    pub max_volume: u64,
    /// The most block entities.
    pub max_block_entities: u64,
    /// The most entities. If a file has more, all of them are left out.
    pub max_entities: u64,
    /// Who upgrades files of older versions of the game. Without anybody they are not loaded.
    pub upgraders: Option<Upgraders>,
    /// Whether everything that could run commands stays out.
    pub without_commands: bool,
}

/// How much of a file did not come along.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// The number of its entities and the limit, if there are more than allowed.
    pub too_many: Option<[u64; 2]>,
    /// How many entities the server could not upgrade.
    pub entities: u64,
    /// The same for block entities. Their blocks are there, without data.
    pub block_entities: u64,
    /// The blocks that have lost their data, and the entities that stayed out, because they could
    /// run commands.
    pub with_commands: [u64; 2],
}

/// A file that was loaded.
#[derive(Debug)]
pub struct Loaded {
    /// Its blocks, block entities, entities and biomes.
    pub clipboard: Clipboard,
    /// Its format.
    pub format: &'static Format,
    /// Names this server does not know, at most ten. Blocks with such names are air now.
    pub unknown: Vec<String>,
    /// How many of them there are.
    pub unknown_count: u32,
    /// What was left out.
    pub left_out: LeftOut,
    /// Whether the file is of a newer version of the game.
    pub is_newer: bool,
    /// Whether it has fences, stairs and the like that do not join the blocks beside them, since its
    /// version of the game did not store that. The updates of the game join them.
    pub is_unjoined: bool,
}

/// A file on its way to a clipboard.
#[derive(Debug)]
pub struct Loading {
    format: Option<&'static Format>,
    bounds: Bounds,
    max_unpacked: u64,
    /// `None` once it is over.
    stage: Option<Stage>,
}

#[derive(Debug)]
enum Stage {
    Outline(Box<(Source, Outline)>),
    Content(Box<Reading>),
    Naming(&'static Format, Box<Naming>),
    Upgrading(&'static Format, Box<Upgrading>),
    Packing {
        packing: Box<Packing>,
        /// The rest of the answer.
        loaded: (&'static Format, LeftOut, [bool; 2]),
    },
}

/// A file whose content is read.
#[derive(Debug)]
struct Reading {
    format: &'static Format,
    source: Source,
    header: Header,
    parts: Parts,
}

impl Loading {
    /// Begins to load a file.
    pub fn new(order: LoadOrder) -> Result<Self, FormatError> {
        let max_unpacked = order.max_unpacked.min(MOST_UNPACKED);
        Ok(Self {
            format: order.format,
            max_unpacked,
            bounds: Bounds {
                states: order.states,
                biomes: order.biomes,
                room: order.room,
                max_volume: order.max_volume,
                max_block_entities: order.max_block_entities,
                max_entities: order.max_entities,
                upgraders: order.upgraders,
                without_commands: order.without_commands,
            },
            stage: Some(Stage::Outline(Box::new((
                open(order.file, max_unpacked)?,
                Outline::default(),
            )))),
        })
    }

    /// Goes on for a millisecond or less, longer with large records and blocks of older versions.
    /// Answers the clipboard once it is there. After that, and after an error, there is nothing more
    /// to do.
    pub fn step(&mut self) -> Result<Option<Loaded>, FormatError> {
        let Some(stage) = self.stage.take() else {
            return Err(FormatError::Damaged);
        };
        let next = match stage {
            Stage::Outline(mut both) => {
                let (source, outline) = &mut *both;
                if outline.step(source)? {
                    let (source, outline) = *both;
                    self.content(source, &outline)?
                } else {
                    Stage::Outline(both)
                }
            }
            Stage::Content(mut reading) => {
                let Reading {
                    source,
                    header,
                    parts,
                    ..
                } = &mut *reading;
                if header.content.step(source, parts)? {
                    let Reading { format, parts, .. } = *reading;
                    match Naming::new(parts)? {
                        Ok(naming) => Stage::Naming(format, Box::new(naming)),
                        Err(parts) => upgrade(format, *parts)?,
                    }
                } else {
                    Stage::Content(reading)
                }
            }
            Stage::Naming(format, mut naming) => {
                if naming.step()? {
                    upgrade(format, naming.finish())?
                } else {
                    Stage::Naming(format, naming)
                }
            }
            Stage::Upgrading(format, mut upgrading) => {
                if upgrading.step()? {
                    pack(format, upgrading.finish())?
                } else {
                    Stage::Upgrading(format, upgrading)
                }
            }
            Stage::Packing {
                mut packing,
                loaded,
            } => {
                if packing.step()? {
                    let (clipboard, strange) = packing.finish()?;
                    let (format, mut left_out, [is_newer, is_unjoined]) = loaded;
                    left_out.with_commands[0] = strange.with_commands;
                    return Ok(Some(Loaded {
                        clipboard,
                        format,
                        unknown: strange.unknown,
                        unknown_count: strange.unknown_count,
                        left_out,
                        is_newer,
                        is_unjoined,
                    }));
                }
                Stage::Packing { packing, loaded }
            }
        };
        self.stage = Some(next);
        Ok(None)
    }

    /// The box of the blocks and the block that lies where they are pasted, while the content is
    /// read: known as soon as the outline is.
    pub fn place(&self) -> Option<(BlockBox, BlockPos)> {
        match &self.stage {
            Some(Stage::Content(reading)) => Some(reading.parts.place()),
            _ => None,
        }
    }

    /// How many chests, signs, entities, stacks of old blocks and the like have been upgraded, and how many there are,
    /// while that is what it is at.
    pub fn upgraded(&self) -> Option<[usize; 2]> {
        match &self.stage {
            Some(Stage::Naming(_, naming)) => Some(naming.progress()),
            Some(Stage::Upgrading(_, upgrading)) => Some(upgrading.progress()),
            _ => None,
        }
    }

    /// Begins with the content of a file whose outline is known.
    fn content(&self, source: Source, outline: &Outline) -> Result<Stage, FormatError> {
        let format = FORMATS.iter().find(|format| (format.recognises)(outline));
        let format = *format.ok_or(FormatError::Unknown)?;
        if self.format.is_some_and(|wanted| wanted != format) {
            return Err(FormatError::Other(format));
        }
        let header = (format.read)(outline)?;
        let parts = Parts::new(&header, self.bounds.clone())?;
        let mut file = source.into_source().into_inner().into_inner();
        file.seek(SeekFrom::Start(0))?;
        Ok(Stage::Content(Box::new(Reading {
            format,
            source: open(file, self.max_unpacked)?,
            header,
            parts,
        })))
    }
}

/// Goes on with the data of blocks and with the entities.
fn upgrade(format: &'static Format, parts: Parts) -> Result<Stage, FormatError> {
    match Upgrading::new(parts) {
        Ok(upgrading) => Ok(Stage::Upgrading(format, Box::new(upgrading))),
        Err(parts) => pack(format, *parts),
    }
}

fn pack(format: &'static Format, parts: Parts) -> Result<Stage, FormatError> {
    let loaded = (
        format,
        parts.left_out,
        [parts.is_newer(), parts.is_unjoined],
    );
    let packing = Box::new(parts.pack()?);
    Ok(Stage::Packing { packing, loaded })
}

fn open(file: Box<dyn SchematicFile>, max_unpacked: u64) -> Result<Source, FormatError> {
    let unpacked = BufReader::with_capacity(BUFFER, GzDecoder::new(file));
    Stream::open(unpacked, max_unpacked).map_err(|error| match error.into() {
        // Whatever it is, it does not even begin like one.
        FormatError::Damaged => FormatError::Unknown,
        error => error,
    })
}

impl fmt::Debug for LoadOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoadOrder")
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for dyn SchematicFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SchematicFile")
    }
}
