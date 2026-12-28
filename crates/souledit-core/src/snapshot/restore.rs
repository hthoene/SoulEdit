//! Puts a part of a world back as it is in a snapshot.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::chunk::{ChunkError, NAMED, OldChunk};
use super::find::{Choice, Finder, Search, Snapshot};
use super::opening::{Opened, Opening, Unpacked};
use super::source::{Source, Wanted};
use super::{MOST_RECORD, SnapshotError, Zone, numbered};
use crate::common::nbt::{Compound, EncodedCompound, Tag};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::section::{BlockEntity, SectionContent};
use crate::common::shape::Shape;
use crate::common::state::{Fact, StateId};
use crate::common::tables::Tables;
use crate::engine::RecordError;
use crate::entity::{can_be_copied, gather_riders, id_of, place, uuid};
use crate::op::is_sparse;
use crate::op::{ColumnOperation, EntityOperation, Operation, Reach, SearchOperation, SearchStep};
use crate::upgrade::{Origin, RecordKind, Upgraders, ancient};
use crate::world::{Entity, OldWorld};

/// As many names that nobody knows are noted.
const MOST_NAMES: usize = 10;
/// As many block entities are upgraded in one go where jobs have to be short.
const UPGRADED_AT_ONCE: usize = 8;

/// What is put back.
#[derive(Debug)]
pub struct RestoreOrder {
    /// Where the snapshots are.
    pub search: Search,
    /// Which one.
    pub choice: Choice,
    /// That of the times in their names.
    pub zone: Zone,
    /// The blocks.
    pub shape: Arc<dyn Shape>,
    /// Whether the biomes come back too.
    pub biomes: bool,
    /// Whether entities come back too, and how many at most. If there are more, none does.
    pub entities: Option<u64>,
    /// What the server knows.
    pub tables: Tables,
    /// Who upgrades snapshots of older versions; without it they are refused.
    pub upgraders: Option<Upgraders>,
    /// Where files are unpacked.
    pub unpacked: Unpacked,
}

/// An edit that puts something back.
#[derive(Debug)]
pub struct Restoring {
    /// Finds the snapshot, opens it and changes the blocks.
    pub operation: Operation,
    /// Adds the entities.
    pub entities: Option<Box<dyn EntityOperation>>,
    /// What came of it.
    pub report: Arc<Report>,
}

/// What an edit has found out while it was computed. Shared with the one who tells it.
#[derive(Debug, Default)]
pub struct Report(Mutex<Findings>);

/// What there is to say about what was put back.
#[derive(Debug, Default)]
pub struct Findings {
    /// Why nothing was put back.
    pub error: Option<SnapshotError>,
    /// The snapshot.
    pub snapshot: Option<Snapshot>,
    /// Newer archives that cannot be read.
    pub passed_over: Vec<String>,
    /// Chunks that stay as they are, and why.
    pub left: HashMap<ChunkError, HashSet<ChunkPos>>,
    /// What the server has said about a chunk it cannot read.
    pub said: Option<String>,
    /// Some names that this server does not know. Their blocks and biomes stay as they are.
    pub unknown: BTreeSet<String>,
    /// Blocks whose data could not be upgraded.
    pub lost: HashSet<BlockPos>,
    /// The same for data from before Minecraft 1.9, which the server does not know.
    pub ancient: HashSet<BlockPos>,
    /// Entities that could not be read.
    pub lost_entities: u64,
    /// The same for those from before Minecraft 1.9.
    pub ancient_entities: u64,
    /// The limit, if there are more entities.
    pub too_many_entities: Option<u64>,
    /// Chunks of versions that kept no biomes for blocks above each other.
    pub without_biomes: HashSet<ChunkPos>,
    /// Whether there are fences and the like that do not join the blocks beside them yet.
    pub is_unjoined: bool,
    /// Whether a newer version has written it.
    pub is_newer: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Report {
    /// Hands out what is there, once the edit is over.
    pub fn take(&self) -> Findings {
        std::mem::take(&mut lock(&self.0))
    }

    fn note(&self, with: impl FnOnce(&mut Findings)) {
        with(&mut lock(&self.0));
    }
}

/// What all parts of the edit share.
#[derive(Debug)]
struct Shared {
    shape: Arc<dyn Shape>,
    biomes: bool,
    upgraders: Option<Upgraders>,
    report: Arc<Report>,
    /// The entities on their way from the search to the end of the edit.
    entities: Mutex<Vec<Entity>>,
}

impl Shared {
    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let chunks = self.shape.chunks()?;
        is_sparse(&self.shape.bounds(), chunks.len()).then_some(chunks)
    }
}

/// Prepares an edit.
pub fn restore(order: RestoreOrder) -> Restoring {
    let report = Arc::new(Report::default());
    let shared = Arc::new(Shared {
        shape: order.shape,
        biomes: order.biomes,
        upgraders: order.upgraders,
        report: Arc::clone(&report),
        entities: Mutex::default(),
    });
    let most = order.entities;
    let finding = Finding {
        shared: Arc::clone(&shared),
        tables: order.tables,
        stage: Stage::Start(Box::new((
            order.search,
            order.choice,
            order.zone,
            order.unpacked,
        ))),
        most_entities: most,
    };
    Restoring {
        operation: Operation::Search(Box::new(finding)),
        entities: most.map(|_| Box::new(Returning(shared)) as _),
        report,
    }
}

/// Opens the snapshot and reads the entities before the first block changes.
#[derive(Debug)]
struct Finding {
    shared: Arc<Shared>,
    tables: Tables,
    stage: Stage,
    most_entities: Option<u64>,
}

#[derive(Debug)]
enum Stage {
    Start(Box<(Search, Choice, Zone, Unpacked)>),
    Opening(Box<Opening>),
    Entities(Arc<Source>, Box<Reading>),
    Over,
}

/// The entities as far as they were read.
#[derive(Debug)]
struct Reading {
    chunks: Chunks,
    most: u64,
    /// Those of a chunk that are still in the form of an older version.
    old: VecDeque<([f64; 3], EncodedCompound)>,
    origin: Origin,
    /// Whether chunks with numbers may not be upgraded, once one was there.
    is_denied: Option<bool>,
    ids: HashSet<u128>,
    bytes: usize,
    found: Vec<Entity>,
}

/// The chunks of a shape one after another, those of a box in rows along its shorter side, so that
/// few region files are in use at a time.
#[derive(Debug)]
enum Chunks {
    These(std::vec::IntoIter<ChunkPos>),
    Box {
        low: ChunkPos,
        high: ChunkPos,
        next: Option<ChunkPos>,
    },
}

impl Chunks {
    fn of(shared: &Shared) -> Self {
        if let Some(chunks) = shared.shape.chunks() {
            return Self::These(chunks.into_iter());
        }
        let bounds = shared.shape.bounds();
        let [low, high] = [bounds.min(), bounds.max()].map(|at| at.section().chunk());
        Self::Box {
            low,
            high,
            next: Some(low),
        }
    }
}

impl Iterator for Chunks {
    type Item = ChunkPos;

    fn next(&mut self) -> Option<ChunkPos> {
        match self {
            Self::These(chunks) => chunks.next(),
            Self::Box { low, high, next } => {
                let at = (*next)?;
                let is_narrow = high.x.abs_diff(low.x) <= high.z.abs_diff(low.z);
                *next = match (at.x < high.x, at.z < high.z) {
                    (true, _) if is_narrow => Some(ChunkPos::new(at.x + 1, at.z)),
                    (_, true) if is_narrow => Some(ChunkPos::new(low.x, at.z + 1)),
                    (_, true) => Some(ChunkPos::new(at.x, at.z + 1)),
                    (true, _) => Some(ChunkPos::new(at.x + 1, low.z)),
                    (false, false) => None,
                };
                Some(at)
            }
        }
    }
}

impl SearchOperation for Finding {
    fn bounds(&self) -> BlockBox {
        self.shared.shape.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        self.shared.chunks()
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn bytes(&self) -> usize {
        match &self.stage {
            Stage::Entities(_, reading) => reading.bytes,
            _ => 0,
        }
    }

    fn step(&mut self, _: &[ChunkPos], _: &dyn OldWorld) -> SearchStep {
        self.go_on().unwrap_or_else(|error| {
            self.stage = Stage::Over;
            self.shared.report.note(|all| all.error = Some(error));
            SearchStep::Done
        })
    }
}

impl Finding {
    fn go_on(&mut self) -> Result<SearchStep, SnapshotError> {
        match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Start(order) => {
                let (search, choice, zone, unpacked) = *order;
                let finder = Finder::new(&search, choice, &zone.find())?;
                let (bounds, chunks) = (self.shared.shape.bounds(), self.shared.shape.chunks());
                let has_entities = self.most_entities.is_some();
                let wanted = Wanted::new(&bounds, chunks.as_deref(), has_entities);
                let opening = Opening::new(search, finder, wanted, unpacked);
                self.stage = Stage::Opening(Box::new(opening));
            }
            Stage::Opening(mut opening) => match opening.step()? {
                Opened::Going => self.stage = Stage::Opening(opening),
                Opened::PassedOver(names) => {
                    let snapshot = opening.snapshot().cloned();
                    self.shared.report.note(|all| {
                        all.snapshot = snapshot;
                        all.passed_over = names;
                    });
                    self.stage = Stage::Opening(opening);
                }
                Opened::Ready(content) => {
                    let source = Arc::new(opening.finish(content, self.tables.clone()));
                    let Some(most) = self.most_entities else {
                        return Ok(self.blocks(source));
                    };
                    let now = self.tables.states.data_version();
                    let reading = Reading {
                        chunks: Chunks::of(&self.shared),
                        most,
                        old: VecDeque::new(),
                        origin: Origin::new(now, now, None),
                        is_denied: None,
                        ids: HashSet::new(),
                        bytes: 0,
                        found: Vec::new(),
                    };
                    self.stage = Stage::Entities(source, Box::new(reading));
                }
            },
            Stage::Entities(source, mut reading) => {
                if reading.step(&self.shared, &source) {
                    *lock(&self.shared.entities) = reading.found;
                    return Ok(self.blocks(source));
                }
                self.stage = Stage::Entities(source, reading);
            }
            Stage::Over => return Ok(SearchStep::Done),
        }
        Ok(SearchStep::Again)
    }

    fn blocks(&self, source: Arc<Source>) -> SearchStep {
        let states = &source.tables().states;
        let air = states
            .find("air")
            .map(|id| states.block(id).default_state());
        let air = air.or_else(|| states.with_fact(Fact::Air).iter().next());
        SearchStep::Go(Operation::Column(Box::new(Returned {
            shared: Arc::clone(&self.shared),
            source,
            air: air.unwrap_or(StateId::KEEP),
            ready: Mutex::default(),
        })))
    }
}

impl Reading {
    /// Reads the entities of another chunk; `true` at the end.
    fn step(&mut self, shared: &Shared, source: &Source) -> bool {
        if let Some((pos, data)) = self.old.pop_front() {
            let upgraders = shared.upgraders.as_ref();
            let data = upgraders
                .and_then(|by| upgraded(by, &self.origin, RecordKind::Entity, &data))
                .and_then(|data| data.decode(crate::entity::LIMITS).ok());
            let is_taken = data.is_some_and(|data| self.take(pos, data).is_some());
            if !is_taken {
                self.lose(shared);
            }
        } else {
            let Some(at) = self.chunks.next() else {
                return true;
            };
            self.read(at, shared, source);
        }
        if self.found.len() as u64 > self.most || self.bytes > MOST_RECORD {
            self.found = Vec::new();
            let most = self.most;
            shared.report.note(|all| all.too_many_entities = Some(most));
            return true;
        }
        false
    }

    fn read(&mut self, at: ChunkPos, shared: &Shared, source: &Source) {
        // Why a chunk cannot be read is told of its blocks.
        let Ok((version, entities)) = source.entities(at) else {
            return;
        };
        let now = source.tables().states.data_version();
        let by = shared.upgraders.as_ref().map(|upgraders| &upgraders.by);
        self.origin = Origin::new(version, now, by);
        if version < now && by.is_none() {
            return;
        }
        // Where the blocks have to stay as they are, the entities do too.
        if version < NAMED
            && !entities.is_empty()
            && let Some(upgraders) = &shared.upgraders
        {
            let ask = || numbered::is_denied(source.tables(), upgraders);
            if *self.is_denied.get_or_insert_with(ask) {
                return;
            }
        }
        for mut data in entities {
            let Some(pos) = place(&data).filter(|pos| pos.iter().all(|at| at.is_finite())) else {
                self.lose(shared);
                continue;
            };
            let block = crate::world::block_at(pos);
            let is_inside = shared
                .shape
                .blocks_in(block.section())
                .contains(block.index());
            if !is_inside {
                continue;
            }
            if version < ancient::NAMED {
                name(&mut data);
            }
            let is_taken = if self.origin.is_old() {
                let data = EncodedCompound::new(&data).ok();
                data.map(|data| self.old.push_back((pos, data)))
            } else {
                self.take(pos, data)
            };
            if is_taken.is_none() {
                self.lose(shared);
            }
        }
    }

    /// Notes that an entity of this chunk cannot be had.
    fn lose(&self, shared: &Shared) {
        shared.report.note(|all| {
            if self.origin.version() < ancient::NAMED {
                all.ancient_entities += 1;
            } else {
                all.lost_entities += 1;
            }
        });
    }

    /// Takes one with the data that this server knows; `None` if something is missing in it.
    fn take(&mut self, pos: [f64; 3], mut data: Compound) -> Option<()> {
        let uuid = data.remove("UUID").as_ref().and_then(uuid)?;
        data.remove("Pos");
        gather_riders(&mut data, pos);
        let data = EncodedCompound::new(&data).ok()?;
        let entity = Entity { uuid, pos, data };
        if self.ids.insert(uuid) && can_be_copied(&entity) {
            self.bytes += entity.bytes();
            self.found.push(entity);
        }
        Some(())
    }
}

/// The data of a block or an entity out of a chunk as this server has it; `None` if it cannot be
/// upgraded.
fn upgraded(
    by: &Upgraders,
    origin: &Origin,
    kind: RecordKind,
    data: &EncodedCompound,
) -> Option<EncodedCompound> {
    if origin.version() >= ancient::NAMED {
        return by.record(origin, kind, data);
    }
    let old = data.decode(crate::entity::LIMITS).ok()?;
    let (version, data) = ancient::recognised(old).ok()?;
    by.record(&origin.with_version(version), kind, &data)
}

/// Gives an entity an id if it has none, as in the first versions: always the same one, so that it
/// does not come back twice.
fn name(data: &mut Compound) {
    if data.get("UUIDMost").is_some() || data.get("UUID").is_some() {
        return;
    }
    if let Ok(bytes) = EncodedCompound::new(data) {
        let [most, least] = id_of(bytes.as_bytes());
        data.insert("UUIDMost", Tag::Long(most));
        data.insert("UUIDLeast", Tag::Long(least));
    }
}

/// Adds the entities that were found.
#[derive(Debug)]
struct Returning(Arc<Shared>);

impl EntityOperation for Returning {
    fn removed(&mut self) -> Result<Vec<Entity>, RecordError> {
        Ok(Vec::new())
    }

    fn creates(&self) -> bool {
        true
    }

    fn added(&mut self) -> Result<Vec<Entity>, RecordError> {
        Ok(std::mem::take(&mut lock(&self.0.entities)))
    }
}

/// Changes the blocks chunk by chunk.
#[derive(Debug)]
struct Returned {
    shared: Arc<Shared>,
    source: Arc<Source>,
    air: StateId,
    /// Chunks that were prepared.
    ready: Mutex<HashMap<ChunkPos, OldChunk>>,
}

impl Returned {
    /// Reads a chunk; `None` if it cannot be had, which is noted.
    fn read(&self, at: ChunkPos) -> Option<OldChunk> {
        let shared = &self.shared;
        let chunk = self
            .source
            .chunk(at, shared.upgraders.as_ref(), shared.biomes);
        shared.report.note(|all| match &chunk {
            Ok(chunk) => {
                let now = self.source.tables().states.data_version();
                all.is_newer |= chunk.origin.version() > now;
                if shared.biomes && !chunk.has_biomes {
                    all.without_biomes.insert(at);
                }
                for name in &chunk.unknown {
                    if all.unknown.len() < MOST_NAMES {
                        all.unknown.insert(name.clone());
                    }
                }
            }
            Err(error) => {
                if *error == ChunkError::Refused {
                    all.said = self.source.said();
                }
                all.left.entry(*error).or_default().insert(at);
            }
        });
        let mut chunk = chunk.ok()?;
        // What lies outside need not be upgraded.
        let shape = &shared.shape;
        chunk.block_entities.retain(|(at, _)| {
            let is_inside = shape.bounds().contains(*at);
            is_inside && shape.blocks_in(at.section()).contains(at.index())
        });
        Some(chunk)
    }

    /// Upgrades the next few block entities; `true` when all are.
    fn upgrade(&self, chunk: &mut OldChunk, count: usize) -> bool {
        let upgraders = self.shared.upgraders.as_ref();
        let Some(upgraders) = upgraders.filter(|_| chunk.origin.is_old()) else {
            return true;
        };
        let left = chunk.block_entities.iter_mut().skip(chunk.upgraded);
        for (at, data) in left.take(count) {
            chunk.upgraded += 1;
            let upgraded = upgraded(upgraders, &chunk.origin, RecordKind::BlockEntity, data);
            *data = upgraded.unwrap_or_else(|| {
                self.shared.report.note(|all| {
                    if chunk.origin.version() < ancient::NAMED {
                        all.ancient.insert(*at);
                    } else {
                        all.lost.insert(*at);
                    }
                });
                EncodedCompound::empty()
            });
        }
        chunk.upgraded >= chunk.block_entities.len()
    }

    fn fill(&self, at: ChunkPos, chunk: &OldChunk, new: &mut SectionContent) {
        let place = at.section(new.y);
        let set = self.shared.shape.blocks_in(place);
        if set.is_empty() {
            return;
        }
        let section = chunk.sections.iter().find(|section| section.y == new.y);
        let Some(section) = section else {
            if chunk.heights.contains(&new.y) {
                new.blocks.fill_set(&set, self.air);
            }
            return;
        };
        new.blocks
            .fill_from(&set, &section.blocks, |block| block, Some);
        if let Some(unjoined) = &section.unjoined {
            let mut here = set.clone();
            here.intersect(unjoined);
            if !here.is_empty() {
                self.shared.report.note(|all| all.is_unjoined = true);
            }
        }
        if let Some(biomes) = section.biomes.as_ref().filter(|_| self.shared.biomes) {
            new.biomes_mut()
                .fill_from(&set, biomes, |block| block, Some);
        }
        let states = &self.source.tables().states;
        let with_data = states.with_fact(Fact::BlockEntity);
        for (at, data) in &chunk.block_entities {
            let state = section.blocks.get(at.index());
            let is_here = at.section().y == new.y && with_data.contains(state);
            if !is_here || data.is_empty() {
                continue;
            }
            if let Ok(data) = chunk.origin.for_block(state, states, data) {
                let block = at.index();
                new.block_entities.push(BlockEntity { block, data });
            }
        }
    }
}

impl ColumnOperation for Returned {
    fn bounds(&self) -> BlockBox {
        self.shared.shape.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        self.shared.chunks()
    }

    fn reach(&self) -> Reach {
        Reach {
            biomes: self.shared.biomes,
            ..Reach::NONE
        }
    }

    fn prepare(&self, at: ChunkPos, _: &dyn OldWorld) -> bool {
        let known = lock(&self.ready).remove(&at);
        let (chunk, is_done) = match known {
            None => {
                let Some(chunk) = self.read(at) else {
                    return false;
                };
                (chunk, false)
            }
            Some(mut chunk) => {
                let is_done = self.upgrade(&mut chunk, UPGRADED_AT_ONCE);
                (chunk, is_done)
            }
        };
        lock(&self.ready).insert(at, chunk);
        !is_done
    }

    fn compute(&self, at: ChunkPos, _: &dyn OldWorld, new: &mut [SectionContent]) {
        let known = lock(&self.ready).remove(&at);
        let Some(mut chunk) = known.or_else(|| self.read(at)) else {
            return;
        };
        self.upgrade(&mut chunk, usize::MAX);
        // The first one of two at a block counts.
        let mut seen = HashSet::new();
        chunk.block_entities.retain(|(at, _)| seen.insert(*at));
        for section in new {
            self.fill(at, &chunk, section);
        }
    }
}
