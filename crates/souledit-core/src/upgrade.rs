//! Content that an older version of the game has written, brought to the version of this server.
//!
//! The server knows how, see [`Upgrade`]. An `Origin` says which version some content is of; what
//! is of the server's own version or a newer one is left as it is.

pub(crate) mod ancient;
mod queue;
mod stack;

use std::fmt::Debug;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::nbt::{Compound, EncodedCompound, Limits, NbtError, Tag, read_named};
use crate::common::state::{Block, DataVersion, StateId, StateTable};

pub(crate) use queue::{Job, Queue, Record};
pub(crate) use stack::{Around, Named, Numbers, Stack, Telling};
pub(crate) use stack::{
    counts_around, fill_pots, has_no_data_now, is_joining, is_missing, kind, looks_around,
};

/// Before this version the data of trapped chests had the type of the others.
const TRAPPED_CHESTS: DataVersion = DataVersion(1624);
/// The last version whose blocks were numbers, 1.12.2. It knows those of all versions before it.
pub(crate) const LAST_NUMBERED: DataVersion = DataVersion(1343);
/// The largest record that the server takes, in bytes.
const MOST_RECORD: usize = 2 << 20;
/// The memory the server needs for the worst record, for each byte of it.
const GROWTH: usize = 100;
/// More than an upgraded record can be.
const LIMITS: Limits = Limits::of_bytes(1 << 30);
/// What a compound with an empty name begins with.
const HEAD: [u8; 3] = [10, 0, 0];

/// Knows what content of older versions is now. Called in the background, by several workers at
/// once.
pub trait Upgrade: Debug + Send + Sync {
    /// The state that the text of an old one stands for; `None` if there is no such block now.
    fn state(&self, from: DataVersion, text: &str) -> Option<StateId>;

    /// The name an old biome has now; `None` for what is no name.
    fn biome(&self, from: DataVersion, name: &str) -> Option<String>;

    /// The data of an entity or a block entity as it would be now. It goes in and comes out as a
    /// whole NBT file with an empty name. `None` if the server refuses it. Can take long.
    fn record(&self, kind: RecordKind, from: DataVersion, nbt: &[u8]) -> Option<Vec<u8>>;

    /// A chunk from before Minecraft 1.13, whose blocks are numbers, as it would be now, with
    /// the dimension it was in. It goes in and comes out like a record. Can take long.
    fn chunk(&self, from: DataVersion, dimension: &str, nbt: &[u8]) -> Result<Vec<u8>, Refused>;

    /// How many jobs may [`help`](Self::help) at a time besides the one that asks.
    fn helpers(&self) -> usize;

    /// Calls `job` in the background until it answers `false`. It may also be dropped.
    fn help(&self, job: Box<dyn FnMut() -> bool + Send>);

    /// Lets a moment pass for the others to go on.
    fn rest(&self);
}

/// Why the server does not upgrade a chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It would take more memory than the server allows for one.
    TooLarge,
    /// The operator has not allowed it.
    Denied,
    /// What the server says.
    Other(String),
}

/// What a record is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKind {
    /// The data of a block.
    BlockEntity,
    /// An entity with all that ride it.
    Entity,
}

/// Who upgrades files, and how much of the server that may take. Copies share the bound.
#[derive(Clone, Debug)]
pub struct Upgraders {
    /// Who does it.
    pub by: Arc<dyn Upgrade>,
    /// How many workers do it at the same time for a file at most.
    pub workers: usize,
    /// The bound for all files together.
    pub room: Arc<UpgradeRoom>,
}

/// Bounds the memory the server takes for upgrades that run at the same time.
#[derive(Debug, Default)]
pub struct UpgradeRoom {
    /// The bytes of the records that are upgraded now.
    used: AtomicUsize,
    /// The most there may be.
    most: AtomicUsize,
}

impl UpgradeRoom {
    /// Changes the bound to so many bytes of memory.
    pub fn limit(&self, memory: usize) {
        self.most.store(memory / GROWTH, Relaxed);
    }

    /// The largest record that is upgraded.
    fn most_record(&self) -> usize {
        self.most.load(Relaxed).min(MOST_RECORD)
    }

    /// Takes room for records of so many bytes, if it is there.
    fn take(&self, bytes: usize) -> bool {
        let most = self.most.load(Relaxed);
        let add = |used: usize| used.checked_add(bytes).filter(|&sum| sum <= most);
        self.used.try_update(Relaxed, Relaxed, add).is_ok()
    }

    fn give(&self, bytes: usize) {
        self.used.fetch_sub(bytes, Relaxed);
    }
}

/// Room that was taken, until it is dropped.
struct Taken<'a>(&'a UpgradeRoom, usize);

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        self.0.give(self.1);
    }
}

impl Upgraders {
    /// Upgrades a single stack on this worker, and waits for the room if others have it.
    pub(crate) fn stack(&self, origin: &Origin, stack: &Stack) -> Result<Named, Refused> {
        let bytes = stack.bytes(self.room.most_record());
        while !self.room.take(bytes) {
            self.by.rest();
        }
        let _taken = Taken(&self.room, bytes);
        stack.upgrade(origin)
    }

    /// Upgrades a single record on this worker, and waits for the room if others have it. `None` if
    /// it cannot be upgraded.
    pub(crate) fn record(
        &self,
        origin: &Origin,
        kind: RecordKind,
        data: &EncodedCompound,
    ) -> Option<EncodedCompound> {
        let bytes = data.as_bytes().len();
        while !self.room.take(bytes) {
            if bytes > self.room.most_record() {
                return None;
            }
            self.by.rest();
        }
        let _taken = Taken(&self.room, bytes);
        origin.record(kind, data)
    }
}

/// The version that has written some content.
#[derive(Clone, Debug)]
pub(crate) struct Origin {
    version: DataVersion,
    /// Who upgrades it; `None` if it needs no upgrade.
    by: Option<Arc<dyn Upgrade>>,
}

impl Origin {
    /// Content of `version` on a server of version `now`.
    pub fn new(version: DataVersion, now: DataVersion, by: Option<&Arc<dyn Upgrade>>) -> Self {
        Self {
            version,
            by: by.filter(|_| version < now).cloned(),
        }
    }

    /// The same for data of another version than the rest.
    pub fn with_version(&self, version: DataVersion) -> Self {
        Self {
            version,
            by: self.by.clone(),
        }
    }

    /// The version.
    pub const fn version(&self) -> DataVersion {
        self.version
    }

    /// Whether data has to be upgraded.
    pub const fn is_old(&self) -> bool {
        self.by.is_some()
    }

    /// The state a text stands for on this server.
    pub fn state(&self, text: &str, states: &StateTable) -> Option<StateId> {
        match &self.by {
            Some(by) => by.state(self.version, text),
            None => states.parse(text).ok(),
        }
    }

    /// The biome a name stands for on this server.
    pub fn biome(&self, name: &str, biomes: &BiomeTable) -> Option<BiomeId> {
        match &self.by {
            Some(by) => biomes.find(&by.biome(self.version, name)?),
            None => biomes.find(name),
        }
    }

    /// The same, but what cannot be upgraded stays as it was: the server takes over what it still
    /// understands. One that is already as it should be costs nothing.
    pub fn now(&self, kind: RecordKind, data: EncodedCompound) -> EncodedCompound {
        if !self.is_old() {
            return data;
        }
        self.record(kind, &data).unwrap_or(data)
    }

    /// The data of a block entity as its block needs it. In old versions the chests that are
    /// trapped had the type of the others.
    pub fn for_block(
        &self,
        state: StateId,
        states: &StateTable,
        data: &EncodedCompound,
    ) -> Result<EncodedCompound, NbtError> {
        const TRAPPED: &str = "minecraft:trapped_chest";
        let is_trapped = || states.block_of(state).map(Block::name) == Some(TRAPPED);
        if self.version >= TRAPPED_CHESTS || !is_trapped() {
            return Ok(data.clone());
        }
        let mut data = data.decode(LIMITS)?;
        data.insert("id", Tag::String(TRAPPED.to_owned()));
        EncodedCompound::new(&data)
    }

    /// A chunk whose blocks are numbers as this server has it.
    pub fn chunk(&self, dimension: &str, nbt: &[u8]) -> Result<Vec<u8>, Refused> {
        match &self.by {
            Some(by) => by.chunk(self.version, dimension, nbt),
            None => Err(Refused::Other("it is not an old one".to_owned())),
        }
    }

    /// The old data of an entity or a block entity as this server has it; `None` if it cannot be
    /// upgraded.
    pub fn record(&self, kind: RecordKind, data: &EncodedCompound) -> Option<EncodedCompound> {
        let by = self.by.as_ref()?;
        let bytes = [&HEAD[..], data.as_bytes()].concat();
        let upgraded = by.record(kind, self.version, &bytes)?;
        drop(bytes);
        let (_, compound) = read_named(&upgraded[..], LIMITS).ok()?;
        // What the server does not know comes back as it was. With such a name it is of no use.
        if has_name(&compound) {
            return None;
        }
        EncodedCompound::new(&compound).ok()
    }
}

/// Whether the type of a block entity or an entity is a name like `EnderChest`, as up to
/// Minecraft 1.10, and no id.
pub(crate) fn has_name(data: &Compound) -> bool {
    matches!(data.get("id"), Some(Tag::String(id)) if id.starts_with(|c: char| c.is_ascii_uppercase()))
}
