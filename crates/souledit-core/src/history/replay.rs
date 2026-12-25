//! Undo and redo: an operation that takes its blocks from the file of an edit, and a recorder that
//! adds to this file what the world holds instead of what the edit had left there.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use super::content::set_values;
use super::file::{Contents, Journal, section_key};
use super::frame::{Kind, Place, Record};
use super::paid::{self, Gains, Payer, Settlement, leaves_undone};
use super::reading::{Correcting, put};
use super::recorder::nobody;
use super::{Direction, EditInfo, Entry, History, HistoryError, Tables};
use crate::common::bytes::Bytes;
use crate::common::pos::{BlockBox, ChunkPos, SECTION_BLOCKS, SectionPos};
use crate::common::section::{BlockEntity, BlockSet, Section, SectionContent};
use crate::common::state::StateId;
use crate::common::storage::Storage;
use crate::engine::{Change, End, EntityChange, EntityTruth, RecordError, Recorder, Summary};
use crate::entity::brought_back;
use crate::op::{ColumnOperation, EntityOperation, Operation, Reach, is_sparse};
use crate::prices::Prices;
use crate::world::{Entity, OldWorld};

/// An undo or redo, ready to run as an edit. It needs no limit.
#[derive(Debug)]
pub struct Replay {
    /// The edit it is about; its world is where this has to run.
    pub info: EditInfo,
    /// Changes the blocks.
    pub operation: Operation,
    /// Marks the edit as taken back or repeated in the end.
    pub recorder: Box<dyn Recorder>,
    /// The entities to remove and to bring back.
    pub entities: Option<Box<dyn EntityOperation>>,
    /// Chunks that the edit has changed and this leaves out, because they are gone.
    pub gone: usize,
    is_redo: bool,
    turn: Box<dyn Settles>,
}

/// Decides how an undo or redo is paid, before it runs.
trait Settles: Debug + Send {
    fn settle(
        &self,
        now: Option<Payer>,
        priced: &dyn Fn(&[String]) -> Arc<Prices>,
    ) -> Result<Option<Settlement>, HistoryError>;

    fn payer(&self) -> Option<u128>;
}

/// How an undo or redo goes about blocks that somebody pays for. What was mined, dropped or paid
/// back must not come into the world once more, so it knows exactly where the edit stands.
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools, reason = "independent facts")]
struct Careful {
    /// Whether earlier undos and redos have not noted how far they came. Then it leaves blocks alone
    /// that are neither those before the edit nor those after it.
    is_vague: bool,
    /// Whether the edit is not taken back everywhere and what is put back is paid anyway.
    is_mixed: bool,
    /// Tells which blocks are not those of the edit.
    prices: Arc<Prices>,
    /// Whether it gets the items of the edit's blocks.
    earns: bool,
    /// Where they are not, for sections of the chunks at work.
    others: Mutex<HashMap<SectionPos, BlockSet>>,
    /// Whether entities are only moved, and not made.
    only_moves: bool,
    entities: Mutex<Moving>,
}

/// The entities of an undo or redo that somebody pays for. After one that was cancelled comes an
/// undo. It adds what the file names as removed alone, and moves what the file names as added too if
/// it finds it in the world. So the file never names one as removed alone that is in the world, and
/// nobody gets what is in it twice.
#[derive(Debug, Default)]
struct Moving {
    /// Those that the edit has only moved, as far as they are not removed yet.
    moves: HashSet<u128>,
    /// Those that were moved, as they were when they were removed.
    went: Vec<Entity>,
    /// Those that are added.
    added: Vec<Entity>,
    /// Those that the edit had added until a replay was cancelled on their way.
    former: Vec<Entity>,
}

/// Removes the entities that the edit has added and brings back those it has removed, or the other
/// way round.
#[derive(Debug)]
struct ReplayEntities<S: Storage> {
    shared: Arc<Shared<S>>,
    to_add: Vec<Entity>,
}

/// The file of the edit, for all jobs together.
#[derive(Debug)]
struct Shared<S: Storage> {
    direction: Direction,
    /// Whether a position may already be in its final state because an earlier undo or redo ended
    /// early.
    is_mixed: bool,
    /// Only where somebody pays or has paid.
    careful: OnceLock<Careful>,
    contents: Contents,
    /// Chunks to leave out. The contents do not name them any more, but may have entities there.
    gone: HashSet<ChunkPos>,
    tables: Tables,
    journal: Mutex<Journal<S::File>>,
    /// What went wrong in a job. The next call of the recorder ends the edit with it.
    failed: Mutex<Option<RecordError>>,
    /// Buffers for reuse, one for each job at the same time.
    buffers: Mutex<Vec<Buffers>>,
}

#[derive(Debug)]
struct Buffers {
    record: Record,
    correcting: Correcting,
    old: SectionContent,
    new: SectionContent,
    compared: Section,
}

#[derive(Debug)]
struct ReplayOperation<S: Storage> {
    shared: Arc<Shared<S>>,
    bounds: BlockBox,
}

#[derive(Debug)]
struct ReplayRecorder<S: Storage> {
    shared: Arc<Shared<S>>,
    history: History<S>,
    number: u32,
    /// When it has begun, for the ledger.
    since: u64,
    /// Whether chunks are left out.
    has_gone: bool,
}

impl Replay {
    pub(super) fn new<S: Storage>(
        history: History<S>,
        entry: Entry,
        direction: Direction,
        journal: Journal<S::File>,
        mut contents: Contents,
        tables: Tables,
        gone: HashSet<ChunkPos>,
    ) -> Self {
        let mut left_out = HashSet::new();
        if !gone.is_empty() {
            contents.chunks.retain(|(at, _)| {
                let is_gone = gone.contains(at);
                if is_gone {
                    left_out.insert(*at);
                }
                !is_gone
            });
        }
        let info = contents.info.clone();
        let bounds = contents.bounds.filter(|_| !contents.chunks.is_empty());
        let has_entities = !contents.entities.is_empty();
        let shared = Arc::new(Shared {
            direction,
            is_mixed: entry.is_mixed,
            careful: OnceLock::new(),
            contents,
            gone,
            tables,
            journal: Mutex::new(journal),
            failed: Mutex::default(),
            buffers: Mutex::default(),
        });
        let operation = bounds.map_or_else(Operation::nothing, |bounds| {
            let shared = Arc::clone(&shared);
            Operation::Column(Box::new(ReplayOperation { shared, bounds }))
        });
        let recorder = ReplayRecorder {
            shared: Arc::clone(&shared),
            since: history.now(),
            history,
            number: entry.number,
            has_gone: !left_out.is_empty(),
        };
        Self {
            info,
            operation,
            recorder: Box::new(recorder),
            is_redo: direction == Direction::Redo,
            turn: Box::new(Turn(Arc::clone(&shared))),
            entities: has_entities.then(|| {
                let to_add = Vec::new();
                Box::new(ReplayEntities { shared, to_add }) as _
            }),
            gone: left_out.len(),
        }
    }
}

impl Replay {
    /// Whether it repeats the edit.
    pub const fn is_redo(&self) -> bool {
        self.is_redo
    }

    /// Who has paid for the edit, if somebody has.
    pub fn payer(&self) -> Option<u128> {
        self.turn.payer()
    }

    /// Decides how it is paid; without this call nobody pays, whatever the edit has cost. `now` is
    /// how the one who asks for it pays at present, `None` if they do not. `priced` answers the
    /// prices with these blocks for free. Touches files.
    pub fn settle(
        &self,
        now: Option<Payer>,
        priced: impl Fn(&[String]) -> Arc<Prices>,
    ) -> Result<Option<Settlement>, HistoryError> {
        self.turn.settle(now, &priced)
    }
}

#[derive(Debug)]
struct Turn<S: Storage>(Arc<Shared<S>>);

impl<S: Storage> Settles for Turn<S> {
    fn settle(
        &self,
        now: Option<Payer>,
        priced: &dyn Fn(&[String]) -> Arc<Prices>,
    ) -> Result<Option<Settlement>, HistoryError> {
        let shared = &*self.0;
        let Contents {
            paid: before,
            moves,
            ending,
            ..
        } = &shared.contents;
        if now.is_none() && before.is_none() && moves.is_none() {
            return Ok(None);
        }
        let is_undone = !leaves_undone(shared.direction);
        let mut journal = lock(&shared.journal);
        if moves.is_none() {
            journal.add_moves(None, [], is_undone, &shared.tables)?;
        }
        let is_split = moves.as_ref().is_some_and(super::paid::Moves::is_split);
        let is_mixed = shared.is_mixed || is_split;
        let gains = before.as_ref().map_or(Gains::Nothing, |paid| paid.gains);
        let is_undo = shared.direction == Direction::Undo;
        let only_moves = now.is_some() && !is_undo;
        let free = before.as_ref().map_or(&[][..], |paid| &paid.free);
        let prices = match &now {
            Some(now) if !is_undo => Arc::clone(&now.prices),
            _ => priced(free),
        };
        let settlement = match shared.direction {
            Direction::Undo => before
                .as_ref()
                .and_then(|before| paid::undo(before, now.as_ref(), priced)),
            Direction::Redo => {
                let (settlement, paid) = paid::redo(before.as_ref(), now, is_mixed);
                if let Some(paid) = paid {
                    journal.add_paid(&paid, &shared.tables)?;
                }
                settlement
            }
        };
        journal.commit(u64::MAX)?;
        let careful = Careful {
            is_vague: shared.is_mixed && moves.is_none() || ending.is_none(),
            is_mixed: is_mixed && gains != Gains::Nothing,
            prices,
            earns: settlement.as_ref().is_some_and(|all| all.terms.earns),
            others: Mutex::default(),
            only_moves,
            entities: Mutex::default(),
        };
        // Nobody asks twice.
        let _ = shared.careful.set(careful);
        Ok(settlement)
    }

    fn payer(&self) -> Option<u128> {
        self.0.contents.paid.as_ref().map(|paid| paid.payer)
    }
}

impl<S: Storage> EntityOperation for ReplayEntities<S> {
    fn removed(&mut self) -> Result<Vec<Entity>, RecordError> {
        let ([added, removed], former) = self.shared.entities()?;
        let (to_remove, mut to_add) = match self.shared.direction {
            Direction::Undo => (added, removed),
            Direction::Redo => (removed, added),
        };
        if let Some(careful) = self.shared.careful.get() {
            let mut moves: HashSet<_> = to_remove.iter().map(|entity| entity.uuid).collect();
            if careful.only_moves {
                to_add.retain(|entity| moves.contains(&entity.uuid));
            }
            let arrive: HashSet<_> = to_add.iter().map(|entity| entity.uuid).collect();
            moves.retain(|uuid| arrive.contains(uuid));
            let mut moving = lock(&careful.entities);
            (moving.moves, moving.former) = (moves, former);
        }
        self.to_add = to_add;
        Ok(to_remove)
    }

    fn asks_who_went(&self) -> bool {
        self.shared.careful.get().is_some()
    }

    fn went(&mut self, mut entities: Vec<Entity>) {
        let Some(careful) = self.shared.careful.get() else {
            return;
        };
        let mut moving = lock(&careful.entities);
        entities.retain(|entity| moving.moves.remove(&entity.uuid));
        let went: HashMap<_, _> = entities.iter().map(|e| (e.uuid, e)).collect();
        let mut arriving = Vec::new();
        for entity in &mut self.to_add {
            if let Some(now) = went.get(&entity.uuid) {
                // If its data cannot be read, it comes back as it was then and not empty.
                *entity = brought_back(entity, now).unwrap_or_else(|_| Entity {
                    pos: entity.pos,
                    ..(*now).clone()
                });
                arriving.push(entity.clone());
            }
        }
        // Until they arrive they are nowhere, and the next undo brings them back.
        let gone: Vec<_> = entities.iter().map(|entity| nobody(entity.uuid)).collect();
        let at_first = match self.shared.direction {
            Direction::Undo => &arriving,
            Direction::Redo => &entities,
        };
        let noted = self.shared.note_entities(EntityChange::Added, &gone);
        let noted = noted.and_then(|()| self.shared.note_entities(EntityChange::Removed, at_first));
        if let Err(error) = noted {
            self.shared.fail(error);
        }
        moving.went = entities;
    }

    fn added(&mut self) -> Result<Vec<Entity>, RecordError> {
        let mut to_add = std::mem::take(&mut self.to_add);
        if let Some(careful) = self.shared.careful.get() {
            // Somebody else has what is still among them.
            let moves = &lock(&careful.entities).moves;
            to_add.retain(|entity| !moves.contains(&entity.uuid));
        }
        Ok(to_add)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Whoever panicked with a lock is a job of this edit, which the engine ends.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<S: Storage> Shared<S> {
    fn load(&self, record: &mut Record, place: Place) -> Result<(), HistoryError> {
        record.load(lock(&self.journal).file(), place)?;
        record.unpack()
    }

    /// The entities that the edit has added and those that it has removed, and those it had added
    /// before.
    fn entities(&self) -> Result<([Vec<Entity>; 2], Vec<Entity>), HistoryError> {
        let load = |record: &mut Record, place| self.load(record, place);
        let (mut lists, former) = self.contents.read_entities_with_former(load)?;
        if !self.gone.is_empty() {
            for list in &mut lists {
                list.retain(|entity| !self.gone.contains(&entity.chunk()));
            }
        }
        Ok((lists, former))
    }

    fn note_entities(&self, list: EntityChange, entities: &[Entity]) -> Result<(), RecordError> {
        if entities.is_empty() {
            return Ok(());
        }
        let mut journal = lock(&self.journal);
        journal.add_entities(list, entities, &self.tables)?;
        journal.commit(u64::MAX)
    }

    fn fail(&self, error: RecordError) {
        lock(&self.failed).get_or_insert(error);
    }

    fn check(&self) -> Result<(), RecordError> {
        lock(&self.failed).clone().map_or(Ok(()), Err)
    }

    /// Calls `with` for each section of the chunk that the edit has changed: what the world should
    /// hold now and what it shall become. Both are "keep" where the edit changed nothing.
    fn each_section(
        &self,
        chunk: ChunkPos,
        mut with: impl FnMut(
            SectionPos,
            &SectionContent,
            &SectionContent,
            &mut Section,
        ) -> Result<(), RecordError>,
    ) -> Result<(), RecordError> {
        let records = self.contents.records_of(chunk);
        if records.is_empty() {
            return Ok(());
        }
        let mut buffers = lock(&self.buffers).pop().unwrap_or_else(|| Buffers {
            record: Record::default(),
            correcting: Correcting::new(),
            old: SectionContent::keep(0),
            new: SectionContent::keep(0),
            compared: Section::uniform(StateId::KEEP),
        });
        let Buffers {
            record,
            correcting,
            old,
            new,
            compared,
        } = &mut buffers;
        for &(_, place) in records {
            self.load(record, place)?;
            let mut bytes = Bytes(&record.raw);
            while !bytes.is_empty() {
                let meaning = &self.contents.meaning;
                meaning
                    .read_change(place, &mut bytes, old, new)
                    .ok_or(HistoryError::Damaged)?;
                let at = chunk.section(new.y);
                if self.contents.is_unwritten(at) || self.is_through(at) {
                    continue;
                }
                correcting.correct(
                    &self.contents,
                    at,
                    [&mut *old, &mut *new],
                    |record, place| self.load(record, place),
                )?;
                if let Some(careful) = self.careful.get() {
                    careful.forget_kept(old, new);
                }
                match self.direction {
                    Direction::Undo => with(at, new, old, compared)?,
                    Direction::Redo => with(at, old, new, compared)?,
                }
            }
        }
        lock(&self.buffers).push(buffers);
        Ok(())
    }

    /// Whether it has nothing to do in a section, because an earlier undo or redo has done it.
    fn is_through(&self, at: SectionPos) -> bool {
        self.careful.get().is_some()
            && self
                .contents
                .moves
                .as_ref()
                .is_some_and(|moves| moves.is_undone(at) == leaves_undone(self.direction))
    }

    /// The blocks it is about if somebody pays or has paid: without those that are the same before
    /// and after the edit, which are not its own.
    fn own_blocks(
        &self,
        careful: &Careful,
        world: &SectionContent,
        from: &SectionContent,
        to: &SectionContent,
        compared: &mut Section,
    ) -> BlockSet {
        let mut own = differing_blocks(from, to, compared);
        if careful.is_vague {
            let mut neither = differing_blocks(from, world, compared);
            neither.intersect(&differing_blocks(to, world, compared));
            own.subtract(&neither);
        }
        if self.direction == Direction::Undo {
            own.subtract(&careful.kept_items(world, from, to, compared));
        }
        own
    }

    /// Notes in which sections of a chunk it is done, or not after all.
    fn move_on(
        &self,
        chunk: ChunkPos,
        heights: impl IntoIterator<Item = i32>,
        is_done: bool,
    ) -> Result<(), RecordError> {
        let is_undone = leaves_undone(self.direction) == is_done;
        let mut journal = lock(&self.journal);
        journal.add_moves(Some(chunk), heights, is_undone, &self.tables)?;
        journal.commit(u64::MAX)
    }

    /// Adds what the world really holds to the file where the edit had left something else.
    fn note_truth(
        &self,
        chunk: ChunkPos,
        world: &SectionContent,
        from: &SectionContent,
        to: &SectionContent,
        own: Option<&BlockSet>,
        compared: &mut Section,
    ) -> Result<(), RecordError> {
        let mut blocks = differing_blocks(from, world, compared);
        let mut biomes = from.differing_biomes(world);
        if let Some(own) = own {
            blocks.intersect(own);
        }
        let careful = self.careful.get();
        let is_mixed = careful.map_or(self.is_mixed, |c| c.is_vague || c.is_mixed);
        let is_same = blocks.is_empty() && biomes.is_empty();
        if is_mixed && !is_same {
            blocks.intersect(&differing_blocks(to, world, compared));
            biomes.intersect(&to.differing_biomes(world));
        }
        if blocks.is_empty() && biomes.is_empty() {
            return Ok(());
        }
        let mut truth = SectionContent::keep(world.y);
        put(&mut truth, world, &blocks, &biomes);
        self.add_truth(leaves_undone(self.direction), chunk, &truth)
    }

    /// Adds what a section holds in place of the edit's new or old content.
    fn add_truth(
        &self,
        is_new: bool,
        chunk: ChunkPos,
        truth: &SectionContent,
    ) -> Result<(), RecordError> {
        let kind = if is_new { Kind::TrueNew } else { Kind::TrueOld };
        let mut journal = lock(&self.journal);
        journal.add_truth(kind, chunk, truth, &self.tables)?;
        journal.commit(u64::MAX)
    }
}

/// The blocks that are something else in the world than in `expected`, where this is not "keep".
pub(super) fn differing_blocks(
    expected: &SectionContent,
    world: &SectionContent,
    compared: &mut Section,
) -> BlockSet {
    compared.copy_from(&expected.blocks);
    let mut differing = compared.keep_unchanged(&world.blocks);
    if !(expected.block_entities.is_empty() && world.block_entities.is_empty()) {
        let mut data = vec![None; SECTION_BLOCKS];
        for BlockEntity { block, data: known } in &expected.block_entities {
            data[block.get()] = Some(known);
        }
        let mut other = BlockSet::EMPTY;
        for entity in &world.block_entities {
            if data[entity.block.get()].take() != Some(&entity.data) {
                other.insert(entity.block);
            }
        }
        let missing = expected.block_entities.iter().map(|entity| entity.block);
        missing
            .filter(|block| data[block.get()].is_some())
            .for_each(|block| other.insert(block));
        other.intersect(&set_values(&expected.blocks));
        differing.unite(&other);
    }
    differing
}

impl<S: Storage> ReplayOperation<S> {
    fn replace(
        &self,
        chunk: ChunkPos,
        old: &dyn OldWorld,
        into: &mut [SectionContent],
    ) -> Result<(), RecordError> {
        let mut done = Vec::new();
        self.shared.each_section(chunk, |at, from, to, compared| {
            let (Some(world), Some(into)) = (
                old.section(at),
                into.iter_mut().find(|section| section.y == at.y),
            ) else {
                // The world has become lower.
                return Ok(());
            };
            let biomes = to.biomes.as_ref().map_or(BlockSet::EMPTY, set_values);
            let Some(careful) = self.shared.careful.get() else {
                self.shared
                    .note_truth(chunk, world, from, to, None, compared)?;
                put(into, to, &set_values(&to.blocks), &biomes);
                return Ok(());
            };
            let world = &*careful.seen(world, from, to);
            let own = self.shared.own_blocks(careful, world, from, to, compared);
            self.shared
                .note_truth(chunk, world, from, to, Some(&own), compared)?;
            put(into, to, &own, &biomes);
            let mut to_do = differing_blocks(to, world, compared);
            to_do.intersect(&own);
            if to_do.is_empty() && to.differing_biomes(world).is_empty() {
                done.push(at.y);
            }
            careful.note_others(at, world, from, compared);
            Ok(())
        })?;
        if done.is_empty() {
            return Ok(());
        }
        self.shared.move_on(chunk, done, true)
    }
}

impl Careful {
    /// Leaves out the data of blocks that the edit has only turned or the like. What was in them
    /// has stayed in them, and somebody may have taken it out.
    fn forget_kept(&self, old: &mut SectionContent, new: &mut SectionContent) {
        let (before, after) = (&old.blocks, &new.blocks);
        for entities in [&mut old.block_entities, &mut new.block_entities] {
            entities.retain(|entity| {
                let [was, is] = [before, after].map(|blocks| blocks.get(entity.block));
                !self.prices.keeps_data(was, is)
            });
        }
    }

    /// The world without the data of these blocks where they still are.
    fn seen<'a>(
        &self,
        world: &'a SectionContent,
        from: &SectionContent,
        to: &SectionContent,
    ) -> Cow<'a, SectionContent> {
        let is_kept = |entity: &BlockEntity| {
            let [is, was, will] = [world, from, to].map(|content| content.blocks.get(entity.block));
            self.prices.keeps_data(was, will) && self.prices.keeps_data(is, was)
        };
        if !world.block_entities.iter().any(is_kept) {
            return Cow::Borrowed(world);
        }
        let mut seen = world.clone();
        seen.block_entities.retain(|entity| !is_kept(entity));
        Cow::Owned(seen)
    }

    /// Where the world does not hold the blocks of the edit.
    fn not_of_edit(
        &self,
        world: &SectionContent,
        from: &SectionContent,
        compared: &mut Section,
    ) -> BlockSet {
        compared.copy_from(&from.blocks);
        let mut others = compared.keep_unchanged(&world.blocks);
        for block in others.clone().iter() {
            let [is, was] = [&world.blocks, &from.blocks].map(|blocks| blocks.get(block));
            if self.prices.is_same(is, was) {
                others.remove(block);
            }
        }
        others
    }

    /// Where the edit has only turned a block or the like, and this block is no longer there:
    /// somebody has its item, so an undo must not put it back.
    fn kept_items(
        &self,
        world: &SectionContent,
        from: &SectionContent,
        to: &SectionContent,
        compared: &mut Section,
    ) -> BlockSet {
        let mut kept = self.not_of_edit(world, from, compared);
        for block in kept.clone().iter() {
            let [was, will] = [&from.blocks, &to.blocks].map(|blocks| blocks.get(block));
            if !self.prices.share_item(was, will) {
                kept.remove(block);
            }
        }
        kept
    }

    /// Notes where the world does not hold the blocks of the edit.
    fn note_others(
        &self,
        at: SectionPos,
        world: &SectionContent,
        from: &SectionContent,
        compared: &mut Section,
    ) {
        if !self.earns {
            return;
        }
        let others = self.not_of_edit(world, from, compared);
        if !others.is_empty() {
            lock(&self.others).insert(at, others);
        }
    }
}

impl<S: Storage> ColumnOperation for ReplayOperation<S> {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let known = &self.shared.contents.chunks;
        let is_listed = !self.shared.gone.is_empty() || is_sparse(&self.bounds, known.len());
        is_listed.then(|| known.iter().map(|&(at, _)| at).collect())
    }

    fn reach(&self) -> Reach {
        Reach {
            biomes: !self.shared.contents.meaning.biomes.is_empty(),
            ..Reach::NONE
        }
    }

    fn others(&self, at: SectionPos) -> Option<BlockSet> {
        lock(&self.shared.careful.get()?.others).remove(&at)
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        if let Err(error) = self.replace(at, old, new) {
            // What is computed after this is no longer recorded, and so not written.
            self.shared.fail(error);
        }
    }
}

impl<S: Storage> Recorder for ReplayRecorder<S> {
    fn record(&mut self, chunk: ChunkPos, changes: &[Change<'_>]) -> Result<(), RecordError> {
        // The file has it all; computing has added what was missing.
        self.shared.check()?;
        if self.shared.careful.get().is_none() {
            return Ok(());
        }
        if self.shared.direction == Direction::Redo {
            self.note_left_out(chunk, changes)?;
        }
        // Should the server stop before they are written, an undo passes over them. That loses
        // something, but doubles nothing.
        let heights = changes.iter().map(|change| change.new.y);
        self.shared.move_on(chunk, heights, true)
    }

    fn correct(&mut self, chunk: ChunkPos, old: &[SectionContent]) -> Result<(), RecordError> {
        self.shared.each_section(chunk, |at, from, to, compared| {
            match old.iter().find(|section| section.y == at.y) {
                Some(world) => {
                    let careful = self.shared.careful.get();
                    let seen = careful.map(|careful| careful.seen(world, from, to));
                    let world = seen.as_deref().unwrap_or(world);
                    let own = careful
                        .map(|c| Box::new(self.shared.own_blocks(c, world, from, to, compared)));
                    let own = own.as_deref();
                    self.shared
                        .note_truth(chunk, world, from, to, own, compared)
                }
                None => Ok(()),
            }
        })
    }

    fn record_entities(
        &mut self,
        change: EntityChange,
        entities: &[Entity],
    ) -> Result<(), RecordError> {
        // The file has them.
        let Some(careful) = self.shared.careful.get() else {
            return Ok(());
        };
        self.shared.check()?;
        if change == EntityChange::Added {
            // From now on they are in the world.
            let mut moving = lock(&careful.entities);
            moving.added = entities.to_vec();
            if self.shared.direction == Direction::Undo {
                let there: Vec<_> = entities.iter().map(|entity| nobody(entity.uuid)).collect();
                self.shared.note_entities(EntityChange::Removed, &there)?;
            } else {
                let went: HashSet<_> = moving.went.iter().map(|entity| entity.uuid).collect();
                moving.added.retain(|entity| went.contains(&entity.uuid));
                self.shared
                    .note_entities(EntityChange::Added, &moving.added)?;
            }
        }
        Ok(())
    }

    fn correct_entities(
        &mut self,
        change: EntityChange,
        truths: &[EntityTruth],
    ) -> Result<(), RecordError> {
        let careful = self.shared.careful.get();
        let [known_as, other] = match self.shared.direction {
            Direction::Undo => [EntityChange::Added, EntityChange::Removed],
            Direction::Redo => [EntityChange::Removed, EntityChange::Added],
        };
        if change == EntityChange::Added {
            // Those that are not added are there, or never will be.
            let Some(careful) = careful else {
                return Ok(());
            };
            let mut moving = lock(&careful.entities);
            let untouched: HashSet<_> = truths.iter().filter_map(EntityTruth::untouched).collect();
            let is_untouched = |entity: &mut Entity| untouched.contains(&entity.uuid);
            let mut left: Vec<_> = moving.added.extract_if(.., is_untouched).collect();
            if self.shared.direction == Direction::Redo {
                left = left.iter().map(|entity| nobody(entity.uuid)).collect();
            }
            return self.shared.note_entities(other, &left);
        }
        if let Some(careful) = careful {
            // Somebody has taken or killed them, so they do not come back at the other place.
            let moves = &lock(&careful.entities).moves;
            let gone = truths.iter().filter_map(|truth| match truth {
                EntityTruth::Gone(uuid) if moves.contains(uuid) => Some(nobody(*uuid)),
                _ => None,
            });
            self.shared
                .note_entities(other, &gone.collect::<Vec<_>>())?;
        }
        let is_mixed = self.shared.is_mixed && self.shared.careful.get().is_none();
        let entities: Vec<_> = truths
            .iter()
            .filter_map(|truth| match truth {
                EntityTruth::Was(entity) => Some(entity.clone()),
                // Otherwise an earlier undo or redo may have removed it.
                EntityTruth::Gone(uuid) if !is_mixed => Some(nobody(*uuid)),
                EntityTruth::Gone(_) | EntityTruth::Untouched(_) => None,
            })
            .collect();
        self.shared.note_entities(known_as, &entities)
    }

    fn flush(&mut self) -> Result<(), RecordError> {
        lock(&self.shared.journal).sync()
    }

    fn finish(&mut self, summary: &Summary, unwritten: &[SectionPos]) -> Result<(), RecordError> {
        let is_done = summary.end == End::Done;
        let is_mixed = self.has_gone
            || summary.not_loaded > 0
            || summary.left_out > 0
            || !summary.unpaid.is_empty();
        if self.shared.careful.get().is_some() {
            self.note_end(unwritten, is_done && !is_mixed)?;
        }
        if is_done
            && self.shared.direction == Direction::Undo
            && let Some(careful) = self.shared.careful.get()
        {
            // No undo follows, but a redo, which needs them all.
            let Moving {
                went,
                added,
                former,
                ..
            } = &mut *lock(&careful.entities);
            went.append(former);
            let there: HashSet<_> = added.iter().map(|entity| entity.uuid).collect();
            went.retain(|entity| there.contains(&entity.uuid));
            self.shared.note_entities(EntityChange::Added, went)?;
            self.shared.note_entities(EntityChange::Removed, added)?;
        }
        self.flush()?;
        self.shared.check()?;
        let size = lock(&self.shared.journal).size();
        if is_done {
            let direction = self.shared.direction;
            self.history
                .replayed(self.number, direction, size, is_mixed)?;
            if direction == Direction::Redo {
                // It is the latest change of its blocks now.
                let info = &self.shared.contents.info;
                self.history.note(info, self.number, self.since);
            }
        } else {
            // Another undo or redo goes on.
            self.history
                .change(self.number, |entry| entry.bytes = size)?;
        }
        Ok(())
    }
}

impl<S: Storage> ReplayRecorder<S> {
    /// Notes where the edit stands after all.
    fn note_end(&self, unwritten: &[SectionPos], is_all: bool) -> Result<(), RecordError> {
        let mut unwritten = unwritten.to_vec();
        unwritten.sort_unstable_by_key(section_key);
        for part in unwritten.chunk_by(|a, b| a.chunk() == b.chunk()) {
            if let Some(first) = part.first() {
                let heights = part.iter().map(|at| at.y);
                self.shared.move_on(first.chunk(), heights, false)?;
            }
        }
        if is_all {
            let is_undone = leaves_undone(self.shared.direction);
            let mut journal = lock(&self.shared.journal);
            journal.add_moves(None, [], is_undone, &self.shared.tables)?;
            journal.commit(u64::MAX)?;
        }
        Ok(())
    }

    /// What a redo leaves out is no longer a part of the edit: an undo must not put back there what
    /// was never taken away.
    fn note_left_out(&self, chunk: ChunkPos, changes: &[Change<'_>]) -> Result<(), RecordError> {
        self.shared.each_section(chunk, |at, from, to, compared| {
            let Some(change) = changes.iter().find(|change| change.new.y == at.y) else {
                return Ok(());
            };
            let seen = self.shared.careful.get();
            let seen = seen.map(|careful| careful.seen(change.old, from, to));
            let old = seen.as_deref().unwrap_or(change.old);
            let mut left = differing_blocks(to, old, compared);
            left.intersect(&differing_blocks(from, to, compared));
            left.subtract(&set_values(&change.new.blocks));
            if left.is_empty() {
                return Ok(());
            }
            let mut truth = SectionContent::keep(at.y);
            put(&mut truth, old, &left, &BlockSet::EMPTY);
            self.shared.add_truth(true, chunk, &truth)
        })
    }
}

impl From<HistoryError> for RecordError {
    fn from(error: HistoryError) -> Self {
        match error {
            HistoryError::Io(error) => error.into(),
            error => Self::Failed(error.to_string()),
        }
    }
}
