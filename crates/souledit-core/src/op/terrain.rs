//! What the generator of a world makes for an edit, as the engine needs it: whole chunks, features
//! and structures. The server's side implements it.

use std::collections::HashMap;
use std::fmt::Debug;
use std::sync::{Mutex, PoisonError};

use crate::common::nbt::EncodedCompound;
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::StateId;
use crate::world::Entity;

/// Chunks of a world that can be copied at once.
pub const MOST_COPIED: usize = 400;

/// The generator of a world. Nothing it does changes the world.
pub trait Terrain: Debug + Send + Sync {
    /// Begins to generate all chunks of a box apart from the world, with the world's seed or
    /// another one.
    fn generate(&self, area: BlockBox, seed: Option<i64>) -> Result<Box<dyn Generated>, Trouble>;

    /// Plans a feature by its id.
    fn feature(&self, id: &str) -> Box<dyn Planner>;

    /// Plans a structure by its id that starts in a chunk.
    fn structure(&self, id: &str, start: ChunkPos) -> Box<dyn Planner>;
}

/// Chunks generated apart from a world. Called in the background, one call at a time.
pub trait Generated: Debug + Send + Sync {
    /// Goes on for some milliseconds. Answers how many steps are done, and of how many.
    fn go_on(&mut self) -> Result<[u32; 2], Trouble>;

    /// Fills sections of a chunk once all steps are done. Each entry of `into` names its height in
    /// `y` and gets blocks and block entities, and biomes if there is a buffer for them.
    fn read(&mut self, chunk: ChunkPos, into: &mut [SectionContent]) -> Result<(), Trouble>;

    /// The entities that belong to the structures in a chunk. Their ids are only different ones.
    fn entities(&self, chunk: ChunkPos) -> Result<Vec<Entity>, Trouble>;

    /// The blocks of a chunk that still have to react once they are in the world: springs flow,
    /// fences connect.
    fn unsettled(&self, chunk: ChunkPos) -> Result<Vec<BlockPos>, Trouble>;
}

/// Plans features or a structure on a copy of a part of the world. Called in the background, one
/// call at a time and in this order.
pub trait Planner: Debug + Send + Sync {
    /// Finds out which part of the world it needs; `None` for the chunk of each place and those
    /// around it.
    fn lay_out(&mut self) -> Result<Option<BlockBox>, Trouble>;

    /// Copies all chunks of a box as they are now. Called again until the answer is `true`: the
    /// world's thread does it.
    fn copy(&mut self, area: BlockBox) -> Result<bool, Trouble>;

    /// What comes to stand at a place, on what is there after the plans before. Without a block if
    /// there is no room.
    fn plan(&mut self, at: BlockPos, seed: u64) -> Result<Planned, Trouble>;

    /// The blocks of all plans so far that still have to react once they are in the world.
    fn unsettled(&self) -> Result<Vec<BlockPos>, Trouble>;
}

/// Blocks that still have to react once what the generator made is in the world. The search that
/// asks the generator notes them, the updates that follow look for them.
#[derive(Debug, Default)]
pub struct Unsettled(Mutex<HashMap<SectionPos, Vec<BlockIndex>>>);

impl Unsettled {
    /// Notes them.
    pub fn add(&self, blocks: impl IntoIterator<Item = BlockPos>) {
        let mut sections = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for at in blocks {
            sections.entry(at.section()).or_default().push(at.index());
        }
    }

    /// Those of a section.
    pub fn blocks_in(&self, at: SectionPos) -> BlockSet {
        let sections = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut set = BlockSet::EMPTY;
        for &block in sections.get(&at).into_iter().flatten() {
            set.insert(block);
        }
        set
    }
}

/// A feature or structure that is not in the world yet.
#[derive(Clone, Debug, Default)]
pub struct Planned {
    /// Its blocks, each once.
    pub blocks: Vec<(BlockPos, StateId)>,
    /// The data of its block entities.
    pub block_entities: Vec<(BlockPos, EncodedCompound)>,
    /// Its entities. Their ids are only different ones.
    pub entities: Vec<Entity>,
}

/// Why the generator gives nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The server or this build of the plugin does not have the functions.
    Missing,
    /// The plugin may not use it. Only the sandbox denies it.
    Denied,
    /// The world has no generator that works apart from it, or not with another seed.
    NoGenerator,
    /// The world is not loaded any more.
    WorldGone,
    /// There is no feature or structure with this id.
    Unknown,
    /// The structure cannot start in this chunk.
    NoStart,
    /// It needs more of the world than can be copied at once.
    TooLarge,
    /// Others use as much of the generator as the server allows. It may be free again soon.
    Busy,
    /// A chunk around the place is not there.
    NotLoaded,
    /// It has more block entities than allowed.
    ManyBlockEntities,
    /// It has more entities than allowed.
    ManyEntities,
    /// Something else, in the words of the server.
    Failed(String),
}
