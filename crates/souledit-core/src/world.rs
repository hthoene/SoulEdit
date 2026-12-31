//! The two views of a world: the live one that the server's side implements ([`WorldAccess`]) and
//! the state before an edit that computing reads ([`OldWorld`]).

use std::fmt;
use std::ops::RangeInclusive;

use crate::common::light::SectionLight;
use crate::common::nbt::{EncodedCompound, Tag};
use crate::common::pos::{BlockPos, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::StateId;

pub use crate::foreign::Later;

/// The live world, usable only on its own thread and during one slice of work. Nothing else
/// happens in the world between two calls of the same slice.
pub trait WorldAccess {
    /// The heights of the lowest and highest section.
    fn heights(&self) -> RangeInclusive<i32>;

    /// Reads sections of a loaded chunk. Each entry of `into` names its height in `y` and gets
    /// blocks and block entities, and biomes if there is a buffer for them.
    fn read(&mut self, chunk: ChunkPos, into: &mut [SectionContent]) -> Result<(), WorldError>;

    /// The light in sections of a loaded chunk, from the lowest of these heights upwards.
    fn read_light(
        &mut self,
        chunk: ChunkPos,
        heights: RangeInclusive<i32>,
    ) -> Result<Vec<SectionLight>, WorldError>;

    /// Writes sections of a loaded chunk, all or, on an error, none, and answers how many blocks
    /// changed. Neighbours are not updated and nothing drops.
    fn write(&mut self, chunk: ChunkPos, sections: &[SectionContent]) -> Result<u32, WorldError>;

    /// The same, but what is replaced drops as if this player had broken it, once it is written.
    fn break_blocks(
        &mut self,
        chunk: ChunkPos,
        sections: &[SectionContent],
        breaker: u128,
    ) -> Result<u32, WorldError>;

    /// Runs the game's updates for blocks of a loaded chunk that are already there, at most
    /// [`MAX_UPDATED`] and no section twice. What they set off may change any block around, and load
    /// chunks: those around it should be loaded before.
    fn update(
        &mut self,
        chunk: ChunkPos,
        blocks: &[(i32, BlockSet)],
        kind: UpdateKind,
    ) -> Result<(), WorldError>;

    /// Has the light of a loaded chunk computed anew from the blocks, after this call and without
    /// telling the end. `false` if so many chunks wait for that already that it has to be asked
    /// again later.
    fn relight(&mut self, chunk: ChunkPos) -> Result<bool, WorldError>;

    /// Whether a chunk can be read and written now.
    fn is_loaded(&self, chunk: ChunkPos) -> bool;

    /// Asks for a chunk without waiting, and has it generated if `generate` and it never was. The
    /// request ends in [`arrived`](Self::arrived), also one that the server refuses. The world
    /// keeps the chunk until [`release`](Self::release), as far as it can.
    fn request(&mut self, chunk: ChunkPos, generate: bool);

    /// The requests that have ended since the last call, and whether the chunk was there then.
    fn arrived(&mut self) -> Vec<(ChunkPos, bool)>;

    /// The chunks that are loaded now.
    fn loaded_chunks(&self) -> Vec<ChunkPos>;

    /// The entities that stand in a loaded chunk, except players and those that ride others:
    /// these are part of the data of what they ride. [`WorldError::NotLoaded`] also as long as
    /// the chunk is there without its entities.
    fn entities(&mut self, chunk: ChunkPos) -> Result<Vec<Entity>, WorldError>;

    /// Removes entities, wherever they are now, with all that ride them except players, and
    /// answers for each what it was at that moment. Nothing drops. `None` if it is gone;
    /// [`WorldError::NotLoaded`] if it may be in the chunk in which it stood. Those of one chunk
    /// belong into one call: it reads the entities of the whole chunk.
    fn remove_entities(&mut self, entities: &[Entity]) -> Vec<Result<Option<Entity>, WorldError>>;

    /// Adds entities, each with its id and all that ride it, and answers for each: `false` if there
    /// is one with this id or the server does not take it.
    fn add_entities(&mut self, entities: &[Entity]) -> Vec<Result<bool, WorldError>>;

    /// A requested chunk is no longer needed, whether it has arrived or not: the world saves and
    /// unloads it soon, unless something else keeps it.
    fn release(&mut self, chunk: ChunkPos);
}

/// The most blocks of one call to [`WorldAccess::update`].
pub const MAX_UPDATED: u32 = 65_536;

/// What the game does for a block that is already there. Edits run the first one for all their
/// blocks before the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateKind {
    /// It takes its shape from the blocks around: fences connect, water and sand start to move,
    /// what has no hold breaks.
    Shapes,
    /// The same where what breaks leaves no items, for ground that was just generated.
    ShapesWithoutDrops,
    /// It and the six blocks around hear of a change: redstone reacts.
    Neighbors,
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

    /// The light of a section: `None` above and below the world, for blocks that are in no world,
    /// such as those of a clipboard, and if [`Reach`](crate::op::Reach) does not ask for it.
    fn light(&self, _at: SectionPos) -> Option<&SectionLight> {
        None
    }

    /// Where to ask for the work to be put off, if it can be done again from the beginning.
    fn later(&self) -> Option<&Later> {
        None
    }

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

impl Entity {
    /// The block in which it stands.
    pub fn block(&self) -> BlockPos {
        block_at(self.pos)
    }

    /// The chunk in which it stands.
    pub fn chunk(&self) -> ChunkPos {
        self.block().section().chunk()
    }

    /// Its type, such as `minecraft:cow`; `None` if its data name none.
    pub fn kind(&self) -> Option<String> {
        match self.data.decode(crate::entity::LIMITS).ok()?.remove("id")? {
            Tag::String(id) => Some(id),
            _ => None,
        }
    }

    /// What it takes in memory.
    pub(crate) fn bytes(&self) -> usize {
        size_of::<Self>() + self.data.as_bytes().len()
    }
}

/// The block in which a point lies.
#[allow(
    clippy::cast_possible_truncation,
    reason = "worlds end long before; what lies beyond counts as the last block"
)]
pub(crate) fn block_at(pos: [f64; 3]) -> BlockPos {
    let [x, y, z] = pos.map(|coordinate| coordinate.floor() as i32);
    BlockPos::new(x, y, z)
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
