//! Takes back what somebody has changed in an area, whatever others have done there since.
//!
//! First a [`Rollback`] finds the edits. It begins once all edits before it that touch the area are
//! over, so that the ledger has them. Then `RolledBack` peels them off, the newest one first: where
//! a block still is as the edit has left it, it becomes what was there before, and the next older
//! edit is asked. Where it is something else, somebody has changed it since, and it stays. The
//! edits of others in the area are asked too: what one of them has left stays.

use std::collections::HashSet;
use std::fmt;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::content::{changed_blocks, set_values};
use super::file::Contents;
use super::frame::{Place, Record};
use super::list::file_name;
use super::question::{self, Answer, Area, Match, Question};
use super::reading::{Correcting, put};
use super::replay::differing_blocks;
use super::{HistoryError, Ledger, Tables};
use crate::common::bytes::Bytes;
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, Section, SectionContent};
use crate::common::shared::Failure;
use crate::common::state::StateId;
use crate::common::storage::Storage;
use crate::op::{ColumnOperation, Operation, Reach, SearchOperation, SearchStep, is_sparse};
use crate::world::OldWorld;

/// The most files open at the same time, besides those that jobs read just now.
const MOST_OPEN: usize = 64;
/// The most memory for the places in the files.
const MOST_BYTES: usize = 64 << 20;
/// How often edits that ran at the same time are asked again at most.
const MOST_ROUNDS: usize = 8;

/// Whose edits are taken back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Those of all sessions.
    Everybody,
    /// Those of the session with this name.
    Session(String),
}

/// What a rollback has met, known once it is over.
#[derive(Debug, Default)]
pub struct Found {
    /// The edits that have changed something in the area.
    pub edits: AtomicU64,
    /// Blocks they have changed and that are something else by now.
    pub stays: AtomicU64,
    /// Edits that cannot be read. What they have changed stays.
    pub unreadable: AtomicU64,
    /// Whether there are too many of them, so that nothing was done.
    pub is_too_much: AtomicBool,
}

/// The chunks that were deleted after an edit of that time, in milliseconds since 1970: what it has
/// changed there is no longer in the world.
type Gone = Box<dyn Fn(u64) -> io::Result<HashSet<ChunkPos>> + Send + Sync>;

/// Finds the edits and then takes them back: the operation of an edit like any other.
pub struct Rollback<S: Storage> {
    question: Question<S>,
    whose: Whose,
    tables: Tables,
    gone: Gone,
    found: Arc<Found>,
    /// All edits, the newest first.
    matches: Vec<Arc<Match<S>>>,
    /// How many of them are looked through; `None` as long as the question goes on.
    looked: Option<usize>,
    parts: Vec<Part<S>>,
    places: Vec<Spot>,
    bytes: usize,
    failure: Option<Failure>,
}

/// An edit that has changed something in the area.
#[derive(Debug)]
struct Part<S> {
    session: Arc<question::Place<S>>,
    number: u32,
    contents: Contents,
    /// Whether it is to be taken back; otherwise it is one of somebody else.
    is_meant: bool,
    /// Whether some positions may be in the state before it, because an undo or redo ended early
    /// or the server stopped.
    is_mixed: bool,
    /// Edits that ran at the same time have the same number.
    group: u64,
    /// Whether it could not be read.
    is_lost: AtomicBool,
}

/// The place of a record of an edit, by the number of the edit.
type Spot = (ChunkPos, u32, Place);

impl<S: Storage> fmt::Debug for Rollback<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rollback")
            .field("whose", &self.whose)
            .field("area", &self.question.area)
            .finish_non_exhaustive()
    }
}

impl<S: Storage> Rollback<S> {
    /// In the box `bounds` of the world with the id `world`, what was ordered from `since_ms` on, in
    /// milliseconds since 1970. `gone` tells which chunks were deleted after an edit of a time.
    pub fn new(
        ledger: Arc<Ledger<S>>,
        tables: Tables,
        whose: Whose,
        (world, bounds, since_ms): (String, BlockBox, u64),
        gone: impl Fn(u64) -> io::Result<HashSet<ChunkPos>> + Send + Sync + 'static,
    ) -> Self {
        let area = Area {
            world,
            bounds,
            since_ms,
        };
        Self {
            question: Question::new(ledger, area),
            whose,
            tables,
            gone: Box::new(gone),
            found: Arc::default(),
            matches: Vec::new(),
            looked: None,
            parts: Vec::new(),
            places: Vec::new(),
            bytes: 0,
            failure: None,
        }
    }

    /// What it meets, to be read when the edit is over.
    pub fn found(&self) -> Arc<Found> {
        Arc::clone(&self.found)
    }

    fn is_meant(&self, edit: &Match<S>) -> bool {
        match &self.whose {
            Whose::Everybody => true,
            Whose::Session(name) => edit.session.name == *name,
        }
    }

    fn go_on(&mut self) -> io::Result<SearchStep> {
        let Some(looked) = self.looked else {
            match self.question.step()? {
                Answer::Later => {}
                Answer::Edit(edit) => self.matches.push(Arc::new(edit)),
                Answer::End => {
                    // Older edits of others have nothing to say any more.
                    let last = self.matches.iter().rposition(|edit| self.is_meant(edit));
                    self.matches.truncate(last.map_or(0, |last| last + 1));
                    self.looked = Some(0);
                }
            }
            return Ok(SearchStep::Again);
        };
        let Some(edit) = self.matches.get(looked).cloned() else {
            return Ok(self.operation());
        };
        self.looked = Some(looked + 1);
        self.look(&edit)?;
        if self.bytes > MOST_BYTES {
            self.found.is_too_much.store(true, Relaxed);
            return Ok(SearchStep::Done);
        }
        Ok(SearchStep::Again)
    }

    /// Notes where the records of an edit are.
    fn look(&mut self, edit: &Match<S>) -> io::Result<()> {
        let is_meant = self.is_meant(edit);
        let mut contents = match edit.open(&self.question.area, &self.tables) {
            Ok(Some((_, contents))) => contents,
            Ok(None) => return Ok(()),
            Err(HistoryError::Io(error)) => return Err(error),
            Err(_) => {
                self.found
                    .unreadable
                    .fetch_add(u64::from(is_meant), Relaxed);
                return Ok(());
            }
        };
        let mut places = std::mem::take(&mut contents.chunks);
        if !places.is_empty() {
            let gone = (self.gone)(edit.line.time_ms)?;
            places.retain(|(chunk, _)| !gone.contains(chunk));
        }
        if places.is_empty() {
            return Ok(());
        }
        let number = u32::try_from(self.parts.len()).unwrap_or(u32::MAX);
        self.bytes += size_of::<Part<S>>()
            + places.len() * size_of::<Spot>()
            + size_of_val(&*contents.corrections);
        self.places.extend(
            places
                .into_iter()
                .map(|(chunk, place)| (chunk, number, place)),
        );
        self.found.edits.fetch_add(u64::from(is_meant), Relaxed);
        self.parts.push(Part {
            session: Arc::clone(&edit.session),
            number: edit.line.number,
            is_mixed: edit.is_mixed || contents.ending.is_none(),
            contents,
            is_meant,
            group: edit.at,
            is_lost: AtomicBool::new(false),
        });
        Ok(())
    }

    /// What takes back the edits that were found.
    fn operation(&mut self) -> SearchStep {
        let mut parts = std::mem::take(&mut self.parts);
        if !parts.iter().any(|part| part.is_meant) {
            return SearchStep::Done;
        }
        // Edits belong together as long as the line of the next one was added while one of those
        // before it ran.
        let beside = |line: u64| {
            let newest_first = |edit: &Arc<Match<S>>| std::cmp::Reverse(edit.at);
            let known = self
                .matches
                .binary_search_by_key(&std::cmp::Reverse(line), newest_first);
            known.map_or(0, |at| u64::from(self.matches[at].line.beside))
        };
        let mut group = (0, u64::MAX);
        for part in &mut parts {
            let line = part.group;
            let from = line.saturating_sub(beside(line));
            group = if line >= group.1 {
                (group.0, group.1.min(from))
            } else {
                (group.0 + 1, from)
            };
            part.group = group.0;
        }
        let mut places = std::mem::take(&mut self.places);
        places.sort_by_key(|(chunk, part, place)| (chunk.x, chunk.z, *part, place.start));
        SearchStep::Go(Operation::Column(Box::new(RolledBack {
            bounds: self.question.area.bounds,
            parts,
            places,
            found: Arc::clone(&self.found),
            files: Mutex::default(),
            buffers: Mutex::default(),
        })))
    }
}

impl<S: Storage> SearchOperation for Rollback<S> {
    fn bounds(&self) -> BlockBox {
        self.question.area.bounds
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn waits_for_all(&self) -> bool {
        true
    }

    fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }

    fn step(&mut self, _: &[ChunkPos], _: &dyn OldWorld) -> SearchStep {
        self.go_on().unwrap_or_else(|error| {
            self.failure = Some(Failure::Backup(error.to_string()));
            SearchStep::Done
        })
    }
}

/// Takes edits back, chunk by chunk, because a record holds one.
#[derive(Debug)]
struct RolledBack<S: Storage> {
    bounds: BlockBox,
    /// The edits, the newest first.
    parts: Vec<Part<S>>,
    /// Sorted by the chunk, then by the edit.
    places: Vec<Spot>,
    found: Arc<Found>,
    /// Those used last are at the end.
    files: Mutex<Vec<(u32, OneFile<S>)>>,
    /// Buffers for reuse, one for each job at the same time.
    buffers: Mutex<Vec<Buffers>>,
}

/// An open file that several jobs may read, one at a time.
type OneFile<S> = Arc<Mutex<<S as Storage>::File>>;

#[derive(Debug)]
struct Buffers {
    record: Record,
    correcting: Correcting,
    old: SectionContent,
    new: SectionContent,
    compared: Section,
}

/// Positions of a section: blocks and biomes.
#[derive(Clone, Debug)]
struct Positions {
    blocks: BlockSet,
    biomes: BlockSet,
}

/// A section on its way back.
#[derive(Debug)]
struct Peeled {
    /// What is there after what was taken back so far.
    now: SectionContent,
    /// Where older edits are still asked.
    open: Positions,
    /// Where something was taken back.
    back: Positions,
    /// Blocks that the edits to be taken back have changed.
    meant: BlockSet,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Each read says where it begins, and buffers are filled anew.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Positions {
    const NONE: Self = Self {
        blocks: BlockSet::EMPTY,
        biomes: BlockSet::EMPTY,
    };

    fn is_empty(&self) -> bool {
        self.blocks.is_empty() && self.biomes.is_empty()
    }

    fn intersect(&mut self, other: &Self) {
        self.blocks.intersect(&other.blocks);
        self.biomes.intersect(&other.biomes);
    }

    fn unite(&mut self, other: &Self) {
        self.blocks.unite(&other.blocks);
        self.biomes.unite(&other.biomes);
    }

    fn subtract(&mut self, other: &Self) {
        self.blocks.subtract(&other.blocks);
        self.biomes.subtract(&other.biomes);
    }

    /// Where the world is something else than `side` says.
    fn differing(side: &SectionContent, world: &SectionContent, compared: &mut Section) -> Self {
        Self {
            blocks: differing_blocks(side, world, compared),
            biomes: side.differing_biomes(world),
        }
    }
}

impl Peeled {
    fn new(world: &SectionContent, bounds: &BlockSet) -> Self {
        Self {
            now: world.clone(),
            open: Positions {
                blocks: bounds.clone(),
                biomes: bounds.clone(),
            },
            back: Positions::NONE,
            meant: BlockSet::EMPTY,
        }
    }

    /// Takes back what an edit has left as it was. Answers where the block is something else than
    /// that, among the positions still open and in `asked`.
    fn peel<S>(
        &mut self,
        part: &Part<S>,
        [old, new]: [&SectionContent; 2],
        asked: Option<&Positions>,
        compared: &mut Section,
    ) -> Positions {
        let mut all = Positions {
            blocks: changed_blocks(new),
            biomes: new.biomes.as_ref().map_or(BlockSet::EMPTY, set_values),
        };
        let touched = all.blocks.clone();
        all.intersect(&self.open);
        if let Some(asked) = asked {
            all.intersect(asked);
        }
        let mut other = Positions::differing(new, &self.now, compared);
        other.intersect(&all);
        let mut before = Positions::NONE;
        if part.is_mixed && !other.is_empty() {
            // Where it is undone already, only the older edits count.
            before = other.clone();
            before.subtract(&Positions::differing(old, &self.now, compared));
            other.subtract(&before);
        }
        if part.is_meant && asked.is_none() {
            let mut touched = touched;
            touched.subtract(&before.blocks);
            self.meant.unite(&touched);
        }
        let mut same = all;
        same.subtract(&other);
        same.subtract(&before);
        if part.is_meant {
            put(&mut self.now, old, &same.blocks, &same.biomes);
            self.back.unite(&same);
        } else {
            self.open.subtract(&same);
        }
        other
    }
}

impl<S: Storage> RolledBack<S> {
    /// The records of a chunk, those of the newest edit first.
    fn records_of(&self, chunk: ChunkPos) -> &[Spot] {
        let key = |(at, ..): &Spot| (at.x, at.z);
        let start = self
            .places
            .partition_point(|spot| key(spot) < (chunk.x, chunk.z));
        let rest = &self.places[start..];
        &rest[..rest.partition_point(|spot| key(spot) == (chunk.x, chunk.z))]
    }

    /// The file of an edit. The one not used for the longest time is closed if there are too many.
    fn file(&self, number: u32) -> Result<OneFile<S>, HistoryError> {
        let mut files = lock(&self.files);
        if let Some(at) = files.iter().position(|(of, _)| *of == number) {
            let known = files.remove(at);
            let file = Arc::clone(&known.1);
            files.push(known);
            return Ok(file);
        }
        if files.len() >= MOST_OPEN {
            files.remove(0);
        }
        let part = &self.parts[number as usize];
        let file = part.session.folder.open(&file_name(part.number))?;
        let file = Arc::new(Mutex::new(file));
        files.push((number, Arc::clone(&file)));
        Ok(file)
    }

    /// Calls `with` for each section that these records of one edit are about: the height, what was
    /// there and what the edit has left, "keep" where it has changed nothing.
    fn each_section(
        &self,
        records: &[Spot],
        buffers: &mut Buffers,
        mut with: impl FnMut(&Part<S>, i32, [&SectionContent; 2], &mut Section),
    ) -> Result<(), HistoryError> {
        let Buffers {
            record,
            correcting,
            old,
            new,
            compared,
        } = buffers;
        let Some(&(chunk, number, _)) = records.first() else {
            return Ok(());
        };
        let part = &self.parts[number as usize];
        let contents = &part.contents;
        let load = |record: &mut Record, place| {
            let file = self.file(number)?;
            record.load(&mut *lock(&file), place)?;
            record.unpack()
        };
        for &(_, _, place) in records {
            load(record, place)?;
            let mut bytes = Bytes(&record.raw);
            while !bytes.is_empty() {
                contents
                    .meaning
                    .read_change(place, &mut bytes, old, new)
                    .ok_or(HistoryError::Damaged)?;
                let at = chunk.section(new.y);
                if contents.is_unwritten(at) || !self.bounds.section_heights().contains(&at.y) {
                    continue;
                }
                correcting.correct(contents, at, [&mut *old, &mut *new], load)?;
                with(part, at.y, [old, new], compared);
            }
        }
        Ok(())
    }

    /// The same for an edit that may turn out to be damaged; then the rest of it counts as if there
    /// was no such edit.
    fn ask(
        &self,
        records: &[Spot],
        buffers: &mut Buffers,
        with: impl FnMut(&Part<S>, i32, [&SectionContent; 2], &mut Section),
    ) {
        let Some(part) = records.first().map(|spot| &self.parts[spot.1 as usize]) else {
            return;
        };
        let is_read = self.each_section(records, buffers, with).is_ok();
        if !is_read && !part.is_lost.swap(true, Relaxed) && part.is_meant {
            self.found.unreadable.fetch_add(1, Relaxed);
        }
    }

    /// Asks edits that ran at the same time. Any of them may have come last in this chunk, so each
    /// is asked again as long as one of the others has got on.
    fn peel(
        &self,
        group: &[Spot],
        buffers: &mut Buffers,
        section: &mut impl FnMut(i32) -> Option<usize>,
        peeled: &mut [Option<Peeled>],
    ) {
        let edits: Vec<_> = group.chunk_by(|a, b| a.1 == b.1).collect();
        // Where each edit has left something else than is there.
        let mut other: Vec<Vec<(usize, Positions)>> = vec![Vec::new(); edits.len()];
        for (records, other) in edits.iter().zip(&mut other) {
            self.ask(records, buffers, |part, y, sides, compared| {
                if let Some(at) = section(y)
                    && let Some(peeled) = &mut peeled[at]
                {
                    let left = peeled.peel(part, sides, None, compared);
                    if !left.is_empty() {
                        other.push((at, left));
                    }
                }
            });
        }
        let rounds = if edits.len() > 1 { MOST_ROUNDS } else { 0 };
        for _ in 0..rounds {
            let mut has_got_on = false;
            for (records, other) in edits.iter().zip(&mut other) {
                for (at, left) in &mut *other {
                    if let Some(peeled) = &peeled[*at] {
                        left.intersect(&peeled.open);
                    }
                }
                other.retain(|(_, left)| !left.is_empty());
                if other.is_empty() {
                    continue;
                }
                self.ask(records, buffers, |part, y, sides, compared| {
                    let asked = section(y);
                    let asked = other.iter_mut().find(|(at, _)| Some(*at) == asked);
                    if let Some((at, left)) = asked
                        && let Some(peeled) = &mut peeled[*at]
                    {
                        let still = peeled.peel(part, sides, Some(left), compared);
                        has_got_on |= still.blocks != left.blocks || still.biomes != left.biomes;
                        *left = still;
                    }
                });
            }
            if !has_got_on {
                break;
            }
        }
        // Somebody has changed it since.
        for (at, left) in other.into_iter().flatten() {
            if let Some(peeled) = &mut peeled[at] {
                peeled.open.subtract(&left);
            }
        }
    }
}

impl<S: Storage> ColumnOperation for RolledBack<S> {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let mut chunks: Vec<_> = self.places.iter().map(|&(chunk, ..)| chunk).collect();
        chunks.dedup();
        is_sparse(&self.bounds, chunks.len()).then_some(chunks)
    }

    fn reach(&self) -> Reach {
        let has_biomes = |part: &Part<S>| !part.contents.meaning.biomes.is_empty();
        Reach {
            biomes: self.parts.iter().any(has_biomes),
            ..Reach::NONE
        }
    }

    fn compute(&self, chunk: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let records = self.records_of(chunk);
        if records.is_empty() {
            return;
        }
        let mut buffers = lock(&self.buffers).pop().unwrap_or_else(|| Buffers {
            record: Record::default(),
            correcting: Correcting::new(),
            old: SectionContent::keep(0),
            new: SectionContent::keep(0),
            compared: Section::uniform(StateId::KEEP),
        });
        let heights: Vec<_> = new.iter().map(|section| section.y).collect();
        let mut peeled: Vec<Option<Peeled>> = heights
            .iter()
            .map(|&y| {
                let at: SectionPos = chunk.section(y);
                let is_asked = |place: &Place| {
                    (i32::from(place.heights[0])..=i32::from(place.heights[1])).contains(&y)
                };
                let is_asked = records.iter().any(|(_, _, place)| is_asked(place));
                let world = old.section(at).filter(|_| is_asked)?;
                Some(Peeled::new(world, &BlockSet::from_box(at, &self.bounds)))
            })
            .collect();
        let mut section = |y| heights.iter().position(|&height| height == y);
        let group = |spot: &Spot| self.parts[spot.1 as usize].group;
        for group in records.chunk_by(|a, b| group(a) == group(b)) {
            self.peel(group, &mut buffers, &mut section, &mut peeled);
        }
        let mut stays = 0;
        for (peeled, into) in peeled.into_iter().zip(new) {
            let Some(mut peeled) = peeled else {
                continue;
            };
            let Positions { blocks, biomes } = &peeled.back;
            put(into, &peeled.now, blocks, biomes);
            let at = chunk.section(into.y);
            peeled
                .meant
                .intersect(&BlockSet::from_box(at, &self.bounds));
            peeled.meant.subtract(blocks);
            stays += u64::from(peeled.meant.count());
        }
        self.found.stays.fetch_add(stays, Relaxed);
        lock(&self.buffers).push(buffers);
    }
}
