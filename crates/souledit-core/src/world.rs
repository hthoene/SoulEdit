//! The two views of a world: the live one that the server's side implements ([`WorldAccess`]) and
//! the state before an edit that computing reads ([`OldWorld`]).

use std::fmt;
use std::ops::RangeInclusive;

use crate::common::nbt::EncodedCompound;
use crate::common::pos::{BlockPos, ChunkPos, SectionPos};
use crate::common::section::SectionContent;
use crate::common::state::StateId;

/// The live world, usable only on its own thread and during one slice of work. Nothing else
/// happens in the world between two calls of the same slice.
pub trait WorldAccess {
    /// The heights of the lowest and highest section.
    fn heights(&self) -> RangeInclusive<i32>;

    /// Reads sections of a loaded chunk. Each entry of `into` names its height in `y` and gets
    /// blocks and block entities, and biomes if there is a buffer for them.
    fn read(&mut self, chunk: ChunkPos, into: &mut [SectionContent]) -> Result<(), WorldError>;

    /// Writes sections of a loaded chunk, all or, on an error, none, and answers how many blocks
    /// changed. Neighbours are not updated and nothing drops.
    fn write(&mut self, chunk: ChunkPos, sections: &[SectionContent]) -> Result<u32, WorldError>;

    /// Whether a chunk can be read and written now.
    fn is_loaded(&self, chunk: ChunkPos) -> bool;

    /// Asks for a chunk without waiting, and has it generated if `generate` and it never was. The
    /// request ends in [`arrived`](Self::arrived), also one that the server refuses. The world
    /// keeps the chunk for a while after that, not forever.
    fn request(&mut self, chunk: ChunkPos, generate: bool);

    /// The requests that have ended since the last call, and whether the chunk was there then.
    fn arrived(&mut self) -> Vec<(ChunkPos, bool)>;

    /// A requested chunk is no longer needed: the world saves and unloads it soon, unless
    /// something else keeps it.
    fn release(&mut self, chunk: ChunkPos);
}

/// Why the world could not be read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorldError {
    /// The chunk is not loaded.
    NotLoaded(ChunkPos),
    /// The section lies above or below the world.
    OutsideWorld(SectionPos),
    /// The world is no longer there.
    Unloaded,
    /// The server refused the call; its reason, for the log.
    Refused(String),
}

/// The world as it was before the edit. Everything an edit computes reads from here, so the order
/// of the work does not matter.
pub trait OldWorld {
    /// The content of a section, `None` above and below the world. Only sections within the
    /// declared [`Reach`](crate::op::Reach) may be asked for.
    fn section(&self, at: SectionPos) -> Option<&SectionContent>;

    /// The state of a single block. For many blocks ask for the section.
    fn state(&self, at: BlockPos) -> Option<StateId> {
        self.section(at.section()).map(|s| s.blocks.get(at.index()))
    }
}

/// An entity as copies and the history keep it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    /// Its unique id.
    pub uuid: u128,
    /// Where it stands (x, y, z).
    pub pos: [f64; 3],
    /// Its data with the type (`id`) but without position and unique id.
    pub data: EncodedCompound,
}

impl fmt::Display for WorldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotLoaded(ChunkPos { x, z }) => write!(f, "chunk {x} {z} is not loaded"),
            Self::OutsideWorld(SectionPos { x, y, z }) => {
                write!(f, "section {x} {y} {z} is outside the world")
            }
            Self::Unloaded => f.write_str("the world is no longer loaded"),
            Self::Refused(reason) => write!(f, "refused by the server: {reason}"),
        }
    }
}

impl std::error::Error for WorldError {}
