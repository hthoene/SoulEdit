//! One edit while it runs: what it has read, computed, recorded and written.

mod guests;
mod paying;
mod rehearsing;

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Sender;

use guests::{Guest, Pending};

use super::budget::{Cost, units};
use super::compute::{
    Column, Compute, Computed, Content, Correction, Job, Packing, Place, Queue, Record, Report,
    Waits, close,
};
use super::entities::{EntityJob, EntityWork};
use super::loading::{Loading, Missing};
use super::memory::{Memory, SECTION_BYTES};
use super::paying::Till;
use super::plan::{ChunkArea, Plan, Position};
use super::searching::{Columns, Search, Searching};
use super::view::{Grid, OldColumn, OldLight, View, ViewCache};
use super::waiting::Shelf;
use super::{
    Allowed, Edit, EditId, End, Executor, Failure, Progress, Recorder, Rehearsal, SessionId,
    Summary, Urgency,
};
use crate::common::biome::BiomeId;
use crate::common::light::SectionLight;
use crate::common::pos::{ChunkPos, SectionPos};
use crate::common::section::{Section, SectionContent, SectionPool};
use crate::op::{Operation, SearchStep};
use crate::world::{WorldAccess, WorldError};

/// Chunks of an edit that are computed at the same time. Enough for all workers; more would only
/// hold memory.
const MAX_COMPUTING: u32 = 64;
/// Sections per call, as many as are cheaper together than alone.
const MAX_SECTIONS: usize = 16;
/// So often a chunk waits for the recorder because something else keeps changing it.
const MAX_CORRECTIONS: u8 = 3;
/// So long an edit waits for another plugin that is busy.
const PATIENCE_NS: u64 = 5_000_000_000;

/// What all edits of an engine work with.
#[derive(Debug)]
pub(super) struct Tools<E> {
    pub executor: E,
    pub reports: Sender<Report>,
    pub pool: SectionPool,
    pub memory: Arc<Memory>,
    pub cost: Cost,
    pub loading: Loading,
    /// Blocks changed by all edits so far, also by those that are over.
    pub changed: u64,
}

/// What an edit can do next on the world's thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Read,
    /// Reads for a chunk out of turn.
    ReadEarly,
    Write,
    Entities,
}

/// What came of reading a chunk.
enum Found {
    /// Its content, `None` if the edit goes on without it.
    Chunk(Option<Arc<OldColumn>>),
    /// It has to be loaded first.
    Later,
}

#[derive(Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts; an enum of all combinations would hide them"
)]
pub(super) struct Running {
    pub id: EditId,
    pub session: SessionId,
    pub urgency: Urgency,
    /// The time it took on the world's thread, to share the budget fairly.
    pub spent_ns: u64,
    /// Until it is over there is nothing to compute.
    search: Option<Searching>,
    operation: Option<Arc<Operation>>,
    /// Those of the sections of the world.
    heights: RangeInclusive<i32>,
    /// Only if its chunks have to be computed one after another.
    in_order: Option<Arc<Queue>>,
    allowed: Option<Arc<dyn Allowed>>,
    breaker: Option<u128>,
    plan: Plan,
    position: Position,
    /// Whether it has read anything.
    begun: bool,
    /// Chunks behind the first unwritten one that are written.
    written_beyond: BTreeSet<u64>,
    /// Chunks that are computed out of turn, until the count in the order of the plan passes them.
    early: BTreeSet<u64>,
    /// Chunks that will be among them once they are read.
    wanted: VecDeque<u64>,
    /// Chunks of the area to be read once more, because a guest changes them.
    read_again: Vec<u64>,
    guests: Vec<Guest>,
    /// Whether it is itself a guest and comes after another edit in some chunks.
    pub is_guest: bool,
    /// Chunks to go through; fewer than planned once the limit is reached.
    chunks: u64,
    limit: Option<u64>,
    limit_reached: bool,
    /// Tells jobs that nobody needs their result.
    cancelled: Arc<AtomicBool>,
    /// Set when it ends early; it is over when all jobs are back.
    end: Option<End>,
    closing: bool,

    entities: Option<EntityWork>,
    /// Whether there is a recorder at all, also while a job has it.
    recorded: bool,
    recorder: Option<Box<dyn Recorder>>,
    /// Only if it pays for its blocks.
    till: Option<Box<Till>>,
    /// Only if it changes nothing and somebody wants to know what it would change.
    rehearsal: Option<Box<Rehearsal>>,
    corrections: Vec<Correction>,
    /// What the recorder has and the world will not get.
    unwritten: Vec<SectionPos>,

    area_columns: Vec<Option<Arc<OldColumn>>>,
    area: Option<Arc<Grid>>,
    /// Old chunks that chunks to come still read.
    window: Columns,
    /// Where old chunks go that wait for long, only if there are so many that they are packed.
    shelf: Option<Arc<Shelf>>,
    /// Chunks that are being packed.
    packing: u32,
    /// Computed chunks behind one that is not, from the number `sequenced` on.
    arrived: VecDeque<Option<Column>>,
    sequenced: u64,
    /// How many chunks have passed the count.
    counted_chunks: u64,
    to_record: Vec<Column>,
    ready: VecDeque<Column>,

    /// Chunks whose work goes on with the next slice, because another plugin was busy.
    put_off: Vec<Compute>,
    can_put_off: bool,
    /// How many chunks are computed.
    computed_chunks: u64,

    jobs: u32,
    computing: u32,
    /// The units (see [`units`]) of all chunks that are computed but not written.
    queued_units: u64,
    /// The units of a chunk, on average over the last ones.
    chunk_units: u64,

    generate: bool,
    /// Whether it has come upon a chunk that was not loaded. From then on it asks for them ahead.
    pub loads: bool,
    /// Whether it cannot read on before the next slice, because a chunk is not there.
    waits_to_read: bool,
    /// The same for writing the first one of `ready`.
    waits_to_write: bool,
    /// Chunks that will not come.
    missing: HashSet<ChunkPos>,

    counted: u64,
    changed: u64,
    left_out: u64,
    not_loaded: HashSet<ChunkPos>,
    started_ns: u64,
}

impl<E: Executor> Tools<E> {
    fn run(&self, edit: EditId, urgency: Urgency, job: impl FnOnce() -> Content + Send + 'static) {
        let reports = self.reports.clone();
        self.executor.run(urgency, move || {
            let content = job();
            // Fails only when the engine is gone, and then nobody needs it.
            let _ = reports.send(Report { edit, content });
        });
    }

    /// Runs a job that comes in pieces.
    fn run_pieces(&self, edit: EditId, urgency: Urgency, job: impl Job) {
        let reports = self.reports.clone();
        let mut job = Some(job);
        self.executor.run_pieces(urgency, move |last_ns| {
            if job.as_mut().is_some_and(|job| job.go_on(E::PIECE, last_ns)) {
                return true;
            }
            if let Some(job) = job.take() {
                let content = job.done();
                let _ = reports.send(Report { edit, content });
            }
            false
        });
    }

    /// Has the next chunk of a queue computed.
    fn run_next(&self, edit: EditId, urgency: Urgency, queue: Arc<Queue>) {
        let reports = self.reports.clone();
        let mut has_begun = false;
        let mut compute: Option<Compute> = None;
        self.executor.run_pieces(urgency, move |last_ns| {
            if !has_begun {
                has_begun = true;
                if !queue.begin() {
                    return false;
                }
            }
            if let Some(job) = &mut compute {
                if job.go_on(E::PIECE, last_ns) {
                    return true;
                }
                if let Some(job) = compute.take() {
                    let content = job.done();
                    let _ = reports.send(Report { edit, content });
                }
            }
            compute = queue.next();
            compute.is_some()
        });
    }

    fn give_all(&mut self, sections: impl IntoIterator<Item = SectionContent>) {
        for section in sections {
            self.pool.give(section);
        }
    }

    /// Takes the buffers back if nobody else reads them.
    fn give_old(&mut self, column: Option<Arc<OldColumn>>) {
        if let Some(column) = column.and_then(Arc::into_inner) {
            self.give_all(column.sections);
        }
    }

    fn give_column(&mut self, column: Column) {
        self.give_all(column.sections);
        self.give_all(column.corrected);
        self.give_old(column.old);
    }

    fn give_view(&mut self, view: View) {
        for column in view.near.columns {
            self.give_old(column);
        }
        self.give_area(view.area);
    }

    fn give_area(&mut self, area: Option<Arc<Grid>>) {
        if let Some(grid) = area.and_then(Arc::into_inner) {
            for column in grid.columns {
                self.give_old(column);
            }
        }
    }
}

impl Running {
    pub fn new(
        id: EditId,
        edit: Edit,
        world: &impl WorldAccess,
        memory: &Arc<Memory>,
        started_ns: u64,
    ) -> Self {
        let heights = world.heights();
        let till = edit.payment.map(|payment| Box::new(Till::new(payment)));
        let may_create = till.as_ref().is_none_or(|till| till.terms.keeps_data);
        let mut running = Self {
            id,
            session: edit.session,
            urgency: edit.urgency,
            spent_ns: 0,
            search: None,
            operation: None,
            plan: Plan::new(&edit.operation, &heights),
            heights,
            in_order: None,
            allowed: edit.allowed.map(Arc::from),
            breaker: edit.breaker,
            position: Position::default(),
            begun: false,
            written_beyond: BTreeSet::new(),
            early: BTreeSet::new(),
            wanted: VecDeque::new(),
            read_again: Vec::new(),
            guests: Vec::new(),
            is_guest: false,
            chunks: 0,
            limit: edit.limit,
            limit_reached: false,
            cancelled: Arc::default(),
            end: None,
            closing: false,
            entities: edit.entities.map(|all| EntityWork::new(all, may_create)),
            recorded: edit.recorder.is_some(),
            recorder: edit.recorder,
            till,
            rehearsal: None,
            corrections: Vec::new(),
            unwritten: Vec::new(),

            area_columns: Vec::new(),
            area: None,
            window: Columns::new(),
            shelf: None,
            packing: 0,
            arrived: VecDeque::new(),
            sequenced: 0,
            counted_chunks: 0,
            to_record: Vec::new(),
            ready: VecDeque::new(),
            put_off: Vec::new(),
            can_put_off: false,
            computed_chunks: 0,
            jobs: 0,
            computing: 0,
            queued_units: 0,
            chunk_units: 0,
            generate: edit.generate,
            loads: false,
            waits_to_read: false,
            waits_to_write: false,
            missing: HashSet::new(),
            counted: 0,
            changed: 0,
            left_out: 0,
            not_loaded: HashSet::new(),
            started_ns,
        };
        running.begin(edit.operation, memory);
        running
    }

    /// Starts with an operation, the first one or what a search has led to.
    fn begin(&mut self, operation: Operation, memory: &Arc<Memory>) {
        self.plan = Plan::new(&operation, &self.heights);
        let operation = match operation {
            Operation::Search(search) => {
                self.search = Some(Searching::new(search));
                return;
            }
            operation => operation,
        };
        self.search = None;
        self.chunks = self.plan.len();
        self.chunk_units = self.plan.heights.clone().count() as u64 * units(4096);
        self.in_order = operation.reach().in_order.then(Arc::default);
        self.can_put_off = operation.can_put_off();
        self.operation = Some(Arc::new(operation));
        let waiting = self.plan.waiting_sections() * SECTION_BYTES as u64;
        self.shelf = memory
            .is_much(waiting)
            .then(|| Arc::new(Shelf::new(Arc::clone(memory))));
    }

    /// Whether later edits have to leave the chunk alone.
    pub fn holds(&self, chunk: ChunkPos) -> bool {
        let lets_others = |search: &Searching| !search.holds_others;
        !self.search.as_ref().is_some_and(lets_others) && self.plan.holds(chunk, self.position)
    }

    /// Whether it still reads or changes something in the chunk, or may do so.
    pub fn uses(&self, chunk: ChunkPos) -> bool {
        self.plan.holds(chunk, self.position) || self.holds_entities(chunk)
    }

    /// Whether later edits have to leave the entities of a chunk alone.
    fn holds_entities(&self, chunk: ChunkPos) -> bool {
        self.entities.as_ref().is_some_and(|work| work.holds(chunk))
    }

    /// The work with entities, if it is its turn and not that of the search or the blocks.
    fn entities_first(&self) -> Option<&EntityWork> {
        self.entities.as_ref().filter(|work| {
            if self.search.is_some() {
                !work.lets_search()
            } else {
                !work.lets_blocks_change()
            }
        })
    }

    /// Every chunk it reads or changes.
    pub fn all_chunks(&self) -> Vec<ChunkPos> {
        if self.search.as_ref().is_some_and(|s| !s.holds_others) {
            return Vec::new();
        }
        self.plan.all().collect()
    }

    /// The chunks it reads next, `None` if it has read all.
    fn next_reads(&self) -> Option<ChunkArea> {
        match self
            .plan
            .area
            .filter(|area| self.position.area < area.len())
        {
            _ if self.chunks == 0 => None,
            Some(area) => Some(ChunkArea::around(area.chunk(self.position.area), 0)),
            None if let (Some(area), Some(&number)) = (self.plan.area, self.read_again.last()) => {
                Some(ChunkArea::around(area.chunk(number), 0))
            }
            // The last ones are being packed.
            None if self.plan.area.is_some() && self.area.is_none() => None,
            None => (self.position.next < self.chunks)
                .then(|| self.plan.needed(self.plan.chunk(self.position.next))),
        }
    }

    /// A new slice: chunks may have come. Some never will.
    pub fn try_again(&mut self, missing: &[Missing]) {
        self.waits_to_read = false;
        self.waits_to_write = false;
        if self.loads {
            let ours = missing.iter().filter(|m| m.generate == self.generate);
            self.missing.extend(ours.map(|m| m.chunk));
        }
    }

    /// Asks for up to `most` chunks that it needs next and that are not loaded. If one was unloaded
    /// before it was written, those behind it are probably gone as well.
    pub fn request(&self, loading: &mut Loading, world: &mut impl WorldAccess, most: usize) {
        if self.end.is_some() || self.closing {
            return;
        }
        let area = self
            .plan
            .area
            .filter(|area| self.position.area < area.len());
        let ahead: Box<dyn Iterator<Item = ChunkPos>> = match (&self.search, area) {
            _ if let Some(work) = self.entities_first() => work.next_chunks(),
            (Some(search), _) => Box::new(search.to_read.iter().rev().copied()),
            (None, Some(area)) => {
                Box::new((self.position.area..area.len()).map(move |number| area.chunk(number)))
            }
            (None, None) => {
                let numbers = self.position.next..self.chunks;
                let needed = numbers.flat_map(|n| self.plan.needed(self.plan.chunk(n)).iter());
                let area = self.area.as_ref().map(|grid| grid.area);
                Box::new(needed.filter(move |&at| !area.is_some_and(|area| area.contains(at))))
            }
        };
        let early = self.early_reads().into_iter();
        let early = early.flat_map(ChunkArea::iter);
        let area = self.plan.area.into_iter();
        let again = area.flat_map(|area| self.read_again.iter().map(move |&n| area.chunk(n)));
        let ahead = early.chain(again).chain(ahead);
        let mut seen = HashSet::new();
        let next = ahead.filter(|chunk| {
            !self.window.contains_key(chunk) && !self.missing.contains(chunk) && seen.insert(*chunk)
        });
        let to_write = self.ready.iter().filter(|_| self.waits_to_write);
        let again = to_write
            .map(|column| column.chunk)
            .filter(|chunk| !self.missing.contains(chunk));
        let chunks = again.chain(next).take(most);
        loading.request(world, chunks, self.generate);
    }

    /// What to do next, given the edits that go before and after this one and the writing time it
    /// may read ahead.
    pub fn next_step(
        &self,
        earlier: &[Self],
        later: &[Self],
        ahead_ns: u64,
        memory: &Memory,
        cost: &Cost,
    ) -> Option<Step> {
        if self.closing {
            return None;
        }
        // A guest reads what others bring and has them write first.
        let later: &[Self] = if self.is_guest { later } else { &[] };
        let is_away = |chunk| {
            later
                .iter()
                .any(|e| matches!(e.pending(chunk), Pending::Away))
        };
        let may_write = || {
            let waits = |(chunk, heights): (ChunkPos, Vec<i32>)| {
                later.iter().any(|edit| edit.makes_wait(chunk, &heights))
            };
            let is_ready = !self.waits_to_write && !self.ready.is_empty();
            is_ready && (later.is_empty() || !self.next_heights().is_some_and(waits))
        };
        if self.end.is_some() {
            // Only what a guest has seen already.
            return may_write().then_some(Step::Write);
        }
        if let Some(work) = self.entities_first() {
            let is_held = work.next_chunk().is_some_and(|chunk| {
                let holds = |edit: &Self| edit.holds(chunk) || edit.holds_entities(chunk);
                earlier.iter().any(holds)
            });
            let may_go_on = work.has_step() && !self.waits_to_read && !is_held;
            return may_go_on.then_some(Step::Entities);
        }
        if let Some(search) = &self.search {
            search.operation.as_ref()?;
            let meets = |edit: &Self| edit.plan.meets(&self.plan);
            if self.waits_to_read || search.waits_for_all && earlier.iter().any(meets) {
                return None;
            }
            let Some(&chunk) = search.to_read.last() else {
                return Some(Step::Read);
            };
            let bytes = self.plan.read_heights.clone().count() * SECTION_BYTES;
            // The first edit goes on whatever the others hold, so they never block each other.
            let fits = search.columns.is_empty() || earlier.is_empty() || memory.has(bytes);
            let is_free = !earlier.iter().any(|edit| edit.holds(chunk)) && !is_away(chunk);
            return (fits && is_free).then_some(Step::Read);
        }
        // With nothing on its way it goes on whatever the others hold.
        let alone = self.has_nothing_under_way() && self.packing == 0;
        let fits = |chunks| alone || memory.has(self.bytes_for(chunks));
        let is_free = |chunk| {
            // What it knows already it does not read again, and guests come after it where it has
            // begun.
            let is_held = |edit: &Self| edit.holds(chunk) && !self.is_host_of(edit.id, chunk);
            self.has_copy(chunk) || !earlier.iter().any(is_held) && !is_away(chunk)
        };
        let queued = self.queued_units + u64::from(self.computing) * self.chunk_units;
        let wanted = self.urgency == Urgency::Interactive || cost.ns(queued) < ahead_ns;
        let (next, step) = match self.early_reads() {
            Some(chunks) => (Some(chunks), Step::ReadEarly),
            None if wanted && self.computing < MAX_COMPUTING => (self.next_reads(), Step::Read),
            None => (None, Step::Read),
        };
        if !self.waits_to_read
            && let Some(chunks) = next
            && fits(chunks)
            && chunks.iter().all(is_free)
        {
            return Some(step);
        }
        may_write().then_some(Step::Write)
    }

    /// What reading these chunks and computing one takes.
    fn bytes_for(&self, chunks: ChunkArea) -> usize {
        let new = chunks
            .iter()
            .filter(|chunk| !self.window.contains_key(chunk));
        let read = new.count() * self.plan.read_heights.clone().count() * SECTION_BYTES;
        // Packed chunks take up to half as much again for a moment, and what is unpacked of them
        // for the recorder as much as the new content.
        let new = self.plan.heights.clone().count() * SECTION_BYTES;
        if self.shelf.is_some() {
            read + read / 2 + 2 * new
        } else {
            read + new
        }
    }

    /// Reads what the next chunk needs, or one out of turn, and has it computed, once all of that
    /// is loaded. A guest needs the edits after it.
    pub fn read<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        world: &mut impl WorldAccess,
        later: &[Self],
        step: Step,
    ) -> Result<(), WorldError> {
        self.begun = true;
        if self.search.is_some() {
            return self.read_for_search(tools, world, later);
        }
        let Some(operation) = self.operation.clone() else {
            return Ok(());
        };
        if let Some(area) = self
            .plan
            .area
            .filter(|area| self.position.area < area.len())
        {
            let chunk = area.chunk(self.position.area);
            let Found::Chunk(column) = self.read_chunk(tools, world, later, chunk)? else {
                return Ok(());
            };
            if let Some(column) = &column {
                self.pack(tools, Waits::Area(self.area_columns.len()), column);
            }
            self.area_columns.push(column);
            self.position.area += 1;
            self.end_area();
            return Ok(());
        }
        if let (Some(area), Some(&number)) = (self.plan.area, self.read_again.last()) {
            let chunk = area.chunk(number);
            let Found::Chunk(column) = self.read_chunk(tools, world, later, chunk)? else {
                return Ok(());
            };
            self.read_again.pop();
            let place = usize::try_from(number).unwrap_or(usize::MAX);
            if let Some(column) = &column {
                self.pack(tools, Waits::Area(place), column);
            }
            if let Some(old) = self.area_columns.get_mut(place) {
                *old = column;
            }
            self.end_area();
            return Ok(());
        }
        let early = self.wanted.front().filter(|_| step == Step::ReadEarly);
        let number = early.copied().unwrap_or(self.position.next);
        let chunk = self.plan.chunk(number);
        let needed = self.plan.needed(chunk);
        let mut columns = Vec::with_capacity(usize::try_from(needed.len()).unwrap_or(0));
        for at in needed.iter() {
            let column = if self
                .area
                .as_ref()
                .is_some_and(|grid| grid.area.contains(at))
            {
                None
            } else if let Some(known) = self.window.get(&at) {
                known.clone()
            } else {
                let Found::Chunk(column) = self.read_chunk(tools, world, later, at)? else {
                    continue;
                };
                if needed.len() > 1 {
                    if let Some(column) = &column {
                        self.pack(tools, Waits::Window(at), column);
                    }
                    self.window.insert(at, column.clone());
                }
                column
            };
            columns.push(column);
        }
        if self.waits_to_read {
            // What was read stays in the window.
            return Ok(());
        }
        if number == self.position.next {
            self.advance(tools);
        } else {
            self.early.insert(number);
        }
        self.wanted.retain(|&wanted| wanted != number);
        let view = View {
            near: Grid {
                area: needed,
                columns,
            },
            area: self.area.clone(),
            unpacked: ViewCache::default(),
            later: self.can_put_off.then(Box::default),
        };
        if view.column(chunk).is_none() {
            tools.give_view(view);
            self.not_loaded.insert(chunk);
            self.arrive(tools, number, Column::empty(number, chunk));
            return Ok(());
        }
        let heights = self.plan.heights.clone();
        let new: Vec<_> = heights.map(|y| tools.pool.take(y)).collect();
        let kept = new.len() * if self.shelf.is_some() { 2 } else { 1 };
        let urgency = if step == Step::ReadEarly {
            Urgency::Interactive
        } else {
            self.urgency
        };
        let compute = Compute {
            number,
            chunk,
            operation,
            allowed: self.allowed.clone(),
            terms: self.till.as_ref().map(|till| Arc::clone(&till.terms)),
            cancelled: Arc::clone(&self.cancelled),
            view,
            permit: tools.memory.take(kept * SECTION_BYTES),
            new,
            at: Place::START,
            urgency,
            put_off: None,
            since: None,
            computed: None,
            spare: Vec::new(),
        };
        self.jobs += 1;
        self.computing += 1;
        if let Some(queue) = &self.in_order {
            queue.push(compute);
            tools.run_next(self.id, urgency, Arc::clone(queue));
        } else {
            tools.run_pieces(self.id, urgency, compute);
        }
        Ok(())
    }

    /// The next chunk is read, and so are those behind it that came out of turn. What nobody reads
    /// any more is given back.
    fn advance<E: Executor>(&mut self, tools: &mut Tools<E>) {
        loop {
            let needed = self.plan.needed(self.plan.chunk(self.position.next));
            self.position.next += 1;
            for at in needed.iter() {
                if self.plan.is_read_before(at, self.position.next)
                    && let Some(column) = self.window.remove(&at)
                {
                    tools.give_old(column);
                }
            }
            if !self.early.contains(&self.position.next) {
                return;
            }
        }
    }

    /// The area is complete once all its chunks are read and none is being packed.
    fn end_area(&mut self) {
        if let Some(area) = self.plan.area
            && self.position.area == area.len()
            && self.read_again.is_empty()
            && self.packing == 0
            && self.area.is_none()
        {
            let columns = std::mem::take(&mut self.area_columns);
            self.area = Some(Arc::new(Grid { area, columns }));
        }
    }

    /// Has an old chunk packed that waits for others, if there are many of them.
    fn pack<E: Executor>(&mut self, tools: &Tools<E>, waits: Waits, open: &Arc<OldColumn>) {
        let Some(shelf) = self.shelf.clone() else {
            return;
        };
        let memory = Arc::clone(&tools.memory);
        let packing = Packing {
            waits,
            open: Arc::clone(open),
            reserve: Some(tools.memory.take(open.sections.len() * SECTION_BYTES / 2)),
            packed: None,
        };
        self.jobs += 1;
        self.packing += 1;
        tools.run(self.id, self.urgency, move || {
            Content::Packed(Box::new(packing.run(&memory, &shelf)))
        });
    }

    /// Takes a packed chunk back.
    pub fn packed<E: Executor>(&mut self, tools: &mut Tools<E>, packing: Packing) {
        self.jobs -= 1;
        self.packing -= 1;
        let Packing {
            waits,
            open,
            packed,
            ..
        } = packing;
        match packed {
            Some(Ok(packed)) => {
                let place = match waits {
                    Waits::Area(number) => self.area_columns.get_mut(number),
                    Waits::Window(chunk) => self.window.get_mut(&chunk),
                };
                // Perhaps it was given up or read again meanwhile.
                if let Some(place) = place
                    && place.as_ref().is_some_and(|old| Arc::ptr_eq(old, &open))
                {
                    tools.give_old(place.replace(Arc::new(packed)));
                }
            }
            Some(Err(failure)) => self.end_early(tools, End::Failed(failure)),
            None => {}
        }
        tools.give_old(Some(open));
        self.end_area();
    }

    /// Reads a chunk, or notes that it has to be loaded.
    fn read_chunk<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        world: &mut impl WorldAccess,
        later: &[Self],
        at: ChunkPos,
    ) -> Result<Found, WorldError> {
        if self.missing.contains(&at) {
            return Ok(Found::Chunk(None));
        }
        let heights = self.plan.read_heights.clone();
        let mut sections: Vec<_> = heights.map(|y| tools.pool.take(y)).collect();
        if self.plan.biomes {
            for section in &mut sections {
                section.biomes = Some(Section::uniform(BiomeId::KEEP));
            }
        }
        let light = self.plan.light.then(|| self.plan.read_heights.clone());
        let read = world.read(at, &mut sections).and_then(|()| {
            let light = light.map(|heights| world.read_light(at, heights));
            light.transpose()
        });
        match read {
            Ok(light) => {
                for edit in later.iter().filter(|_| self.is_guest) {
                    if let Pending::Here(column) = edit.pending(at) {
                        column.lay_over(&mut sections);
                    }
                }
                Ok(Found::Chunk(Some(Arc::new(OldColumn {
                    _permit: tools.memory.take(sections.len() * SECTION_BYTES),
                    sections,
                    packed: None,
                    light: light.map(|sections| {
                        let bytes = sections.len() * size_of::<SectionLight>();
                        Arc::new(OldLight {
                            from: *self.plan.read_heights.start(),
                            sections,
                            _permit: tools.memory.take(bytes),
                        })
                    }),
                }))))
            }
            Err(error) => {
                tools.give_all(sections);
                match error {
                    // Nothing is loaded for a rehearsal.
                    WorldError::NotLoaded(_) if self.rehearsal.is_some() => Ok(Found::Chunk(None)),
                    WorldError::NotLoaded(_) => {
                        self.loads = true;
                        self.waits_to_read = true;
                        Ok(Found::Later)
                    }
                    error => Err(error),
                }
            }
        }
    }

    /// Reads the next chunk for the search, or lets it go on when it has all.
    fn read_for_search<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        world: &mut impl WorldAccess,
        later: &[Self],
    ) -> Result<(), WorldError> {
        let next = self.search.as_ref().and_then(|s| s.to_read.last().copied());
        let column = match next {
            Some(chunk) => match self.read_chunk(tools, world, later, chunk)? {
                Found::Chunk(column) => Some((chunk, column)),
                Found::Later => return Ok(()),
            },
            None => None,
        };
        let Some(search) = &mut self.search else {
            return Ok(());
        };
        search.to_read.pop();
        search.columns.extend(column);
        if search.to_read.is_empty()
            && let Some(job) = search.job(&self.cancelled)
        {
            self.jobs += 1;
            tools.run_pieces(self.id, self.urgency, job);
        }
        Ok(())
    }

    /// Takes a search back after a step.
    pub fn searched<E: Executor>(&mut self, tools: &mut Tools<E>, done: Search) {
        self.jobs -= 1;
        let is_missing = |chunk: &ChunkPos| matches!(done.columns.get(chunk), Some(None));
        self.not_loaded
            .extend(done.asked.iter().copied().filter(is_missing));
        for column in done.columns.into_values() {
            tools.give_old(column);
        }
        if self.end.is_some() {
            return;
        }
        match done.next.unwrap_or(Ok(SearchStep::Done)) {
            Ok(SearchStep::Read(chunks)) => {
                if let Some(search) = &mut self.search {
                    search.seen += done.asked.len() as u64;
                    search.permit = Some(tools.memory.take(done.operation.bytes()));
                    search.operation = Some(done.operation);
                    search.ask(chunks);
                }
            }
            Ok(SearchStep::Go(operation)) => self.begin(operation, &tools.memory),
            Ok(SearchStep::Done | SearchStep::Again) => self.search = None,
            Err(failure) => self.end_early(tools, End::Failed(failure)),
        }
    }

    /// Takes a chunk back whose work has to go on later. If nothing has got on for too long, the edit
    /// ends.
    pub fn put_off<E: Executor>(&mut self, tools: &mut Tools<E>, mut compute: Compute) {
        let now = tools.executor.now_ns();
        let place = compute.standstill(self.computed_chunks);
        let since = compute.since.filter(|since| since.0 == place);
        let since = since.unwrap_or_else(|| Box::new((place, now)));
        let (_, began) = *since;
        compute.since = Some(since);
        let failure = compute.put_off.take();
        if now - began >= PATIENCE_NS
            && let Some(failure) = failure
        {
            compute.computed = Some(Err(*failure));
            return self.computed(tools, compute.into_computed());
        }
        self.put_off.push(compute);
        if self.cancelled.load(Relaxed) {
            self.go_on(tools);
        }
    }

    /// Goes on with the chunks that were put off.
    pub fn go_on<E: Executor>(&mut self, tools: &Tools<E>) {
        for compute in self.put_off.drain(..) {
            tools.run_pieces(self.id, compute.urgency, compute);
        }
    }

    /// Takes a computed chunk back.
    pub fn computed<E: Executor>(&mut self, tools: &mut Tools<E>, computed: Computed) {
        let Computed {
            number,
            column,
            spare,
            view,
        } = computed;
        self.jobs -= 1;
        self.computing -= 1;
        self.computed_chunks += 1;
        tools.give_all(spare);
        match column {
            // Behind the block at which the limit ends the edit.
            Err(_) if number >= self.chunks => {}
            Err(failure) => self.end_early(tools, End::Failed(failure)),
            Ok(column) if self.end.is_some() || number >= self.chunks => tools.give_column(column),
            Ok(mut column) => {
                if self.compares() && !column.sections.is_empty() {
                    let old = view.column(column.chunk);
                    column.old = old.filter(|old| old.packed.is_none()).cloned();
                }
                let units: u64 = column.changed.iter().map(|&changed| units(changed)).sum();
                self.queued_units += units;
                self.chunk_units = (self.chunk_units * 3 + units) / 4;
                self.arrive(tools, number, column);
            }
        }
        tools.give_view(view);
    }

    /// Puts a chunk in its place and passes on all that have no gap before them. Counting here,
    /// in the order of the plan, ends every run at the same block. Only a chunk that a guest waits
    /// for is counted out of turn.
    fn arrive<E: Executor>(&mut self, tools: &mut Tools<E>, number: u64, column: Column) {
        if number < self.sequenced || self.early.contains(&number) {
            self.count(tools, column);
        } else {
            let place = usize::try_from(number - self.sequenced).unwrap_or(usize::MAX);
            if self.arrived.len() <= place {
                self.arrived.resize_with(place + 1, || None);
            }
            self.arrived[place] = Some(column);
        }
        while self.sequenced < self.chunks {
            let is_counted = self.early.remove(&self.sequenced);
            if is_counted {
                self.arrived.pop_front();
                self.sequenced += 1;
            } else if let Some(Some(column)) = self.arrived.pop_front_if(|c| c.is_some()) {
                self.sequenced += 1;
                self.count(tools, column);
            } else {
                break;
            }
        }
        self.record(tools);
    }

    /// Counts the blocks of a chunk, up to the limit, and passes it on.
    fn count<E: Executor>(&mut self, tools: &mut Tools<E>, mut column: Column) {
        let mut total: u64 = column.changed.iter().copied().map(u64::from).sum();
        let left = self.limit.map_or(u64::MAX, |limit| limit - self.counted);
        if total > left {
            column.cut(left);
            if let Some(till) = &self.till {
                column.bill(&till.terms);
            }
            total = left;
            self.limit_reached = true;
            self.chunks = self.sequenced;
            self.wanted.clear();
            self.cancelled.store(true, Relaxed);
            for column in self.arrived.drain(..).flatten() {
                tools.give_column(column);
            }
        }
        self.counted += total;
        self.counted_chunks += 1;
        if self.till.is_some() {
            self.pay(tools, column);
        } else {
            self.pass_on(column);
        }
    }

    /// A chunk is counted and paid.
    fn pass_on(&mut self, column: Column) {
        if self.recorded {
            self.to_record.push(column);
        } else {
            self.ready.push_back(column);
        }
    }

    /// Whether it reads each section once more before it writes it.
    const fn compares(&self) -> bool {
        self.recorded || self.till.is_some()
    }

    /// Hands everything that waits for the recorder to it, unless it is still busy.
    fn record<E: Executor>(&mut self, tools: &Tools<E>) {
        if self.corrections.is_empty() && self.to_record.is_empty() {
            return;
        }
        let Some(recorder) = self.recorder.take() else {
            return;
        };
        let record = Record {
            recorder,
            corrections: std::mem::take(&mut self.corrections),
            columns: std::mem::take(&mut self.to_record),
            flush: self.urgency == Urgency::Bulk,
            recorded: 0,
            result: Ok(()),
        };
        self.jobs += 1;
        let urgency = if self.guests.is_empty() {
            self.urgency
        } else {
            Urgency::Interactive
        };
        tools.run_pieces(self.id, urgency, record);
    }

    /// Takes the recorder back.
    pub fn recorded<E: Executor>(&mut self, tools: &mut Tools<E>, record: Record) {
        self.jobs -= 1;
        self.recorder = Some(record.recorder);
        self.ready.extend(record.columns);
        // Their turn came before that of all that are ready.
        for Correction { old, column, .. } in record.corrections.into_iter().rev() {
            if let Some(mut column) = column {
                let known = &mut column.corrected;
                known.retain(|section| old.iter().all(|new| new.y != section.y));
                known.extend(old);
                self.ready.push_front(column);
            } else {
                tools.give_all(old);
            }
        }
        if let Err(failure) = record.result {
            self.end_early(tools, End::Failed(failure));
            self.corrections.clear();
        } else if self.end.is_some() {
            self.drop_waiting(tools);
        }
        self.record(tools);
    }

    /// Writes as many sections of the next chunk as fit into the time, at least one.
    pub fn write<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        world: &mut impl WorldAccess,
        left_ns: u64,
    ) -> Result<(), WorldError> {
        if !self.limit_reached
            && self.end.is_none()
            && let Some(failure) = self.operation.as_ref().and_then(|op| op.failure())
        {
            let failure = failure.into();
            self.end_early(tools, End::Failed(failure));
            return Ok(());
        }
        let Some(column) = self.ready.pop_front() else {
            return Ok(());
        };
        if self.rehearsal.is_some() {
            self.note(tools, world, column);
            return Ok(());
        }
        self.write_part(tools, world, column, (MAX_SECTIONS, left_ns))
    }

    /// Writes at most so many of the next sections of a chunk in at most this time, but one in any
    /// case.
    fn write_part<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        world: &mut impl WorldAccess,
        mut column: Column,
        (most, left_ns): (usize, u64),
    ) -> Result<(), WorldError> {
        if column.is_written() {
            self.written(tools, world, column);
            return Ok(());
        }
        let waiting = &column.changed[column.written..];
        let mut cost = 0;
        let mut count = 0;
        for &changed in waiting.iter().take(most.min(MAX_SECTIONS)) {
            if count > 0 && tools.cost.ns(cost + units(changed)) > left_ns {
                break;
            }
            cost += units(changed);
            count += 1;
        }
        let part = column.written..column.written + count;
        let mut correction = None;
        if self.compares() {
            match Self::changed_since(tools, world, &column, part.clone()) {
                Ok(old) if old.is_empty() => {}
                Ok(old) => {
                    self.correct_bills(&mut column, &old);
                    // Fewer blocks may be left to write.
                    cost = column.changed[part.clone()]
                        .iter()
                        .copied()
                        .map(units)
                        .sum();
                    let chunk = column.chunk;
                    column.corrections += 1;
                    if self.recorded && column.corrections <= MAX_CORRECTIONS {
                        let column = Some(column);
                        self.corrections.push(Correction { chunk, old, column });
                        self.record(tools);
                        return Ok(());
                    }
                    if self.recorded {
                        let old = column.as_recorded(&old).unwrap_or(old);
                        let column = None;
                        correction = Some(Correction { chunk, old, column });
                    }
                }
                Err(error) => return self.not_written(tools, world, column, error),
            }
        }
        // The world does not count blocks of which only the data changes.
        let changed: u32 = column.changed[part.clone()].iter().sum();
        let before = tools.executor.now_ns();
        let sections = &column.sections[part];
        let result = match self.breaker {
            None => world.write(column.chunk, sections),
            Some(breaker) => world.break_blocks(column.chunk, sections, breaker),
        };
        tools.cost.learn(cost, tools.executor.now_ns() - before);
        match result {
            Ok(_) => {
                self.changed += u64::from(changed);
                tools.changed += u64::from(changed);
            }
            Err(error) => return self.not_written(tools, world, column, error),
        }
        self.queued_units -= cost;
        if let Some(till) = &mut self.till {
            till.written(&column.bills()[column.written..column.written + count]);
        }
        column.written += count;
        if column.is_written() {
            self.written(tools, world, column);
        } else {
            self.ready.push_front(column);
        }
        if let Some(correction) = correction {
            self.corrections.push(correction);
            self.record(tools);
        }
        Ok(())
    }

    /// The present content of those sections in `part` that differ from what was recorded.
    fn changed_since<E: Executor>(
        tools: &mut Tools<E>,
        world: &mut impl WorldAccess,
        column: &Column,
        part: std::ops::Range<usize>,
    ) -> Result<Vec<SectionContent>, WorldError> {
        let mut now = Vec::with_capacity(part.len());
        for new in &column.sections[part] {
            let mut section = tools.pool.take(new.y);
            if column
                .old_section(new.y)
                .is_some_and(|old| old.biomes.is_some())
            {
                section.biomes = Some(Section::uniform(BiomeId::KEEP));
            }
            now.push(section);
        }
        let result = world.read(column.chunk, &mut now);
        let mut different = Vec::new();
        for section in now {
            let same = column
                .old_section(section.y)
                .is_some_and(|old| is_same(old, &section));
            if same || result.is_err() {
                tools.pool.give(section);
            } else {
                different.push(section);
            }
        }
        result.map(|()| different)
    }

    /// A chunk that was unloaded in the meantime is loaded again, and left out if that fails.
    /// Other errors end the edit.
    fn not_written<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        world: &mut impl WorldAccess,
        column: Column,
        error: WorldError,
    ) -> Result<(), WorldError> {
        if !matches!(error, WorldError::NotLoaded(_)) {
            self.note_unwritten(&column);
            tools.give_column(column);
            return Err(error);
        }
        if !self.missing.contains(&column.chunk) && self.end.is_none() {
            self.loads = true;
            self.waits_to_write = true;
            self.ready.push_front(column);
            return Ok(());
        }
        self.not_loaded.insert(column.chunk);
        self.note_unwritten(&column);
        self.queued_units -= column.units_left();
        self.written(tools, world, column);
        Ok(())
    }

    /// What is left of a chunk will not come into the world.
    fn note_unwritten(&mut self, column: &Column) {
        if self.recorded {
            self.unwritten.extend(column.unwritten());
        }
        if let Some(till) = &mut self.till {
            till.drop_paid(column);
        }
    }

    fn written<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        world: &mut impl WorldAccess,
        column: Column,
    ) {
        self.written_beyond.insert(column.number);
        while self.written_beyond.remove(&self.position.written) {
            self.position.written += 1;
        }
        if self.loads && !self.has_guest_at(column.chunk) {
            tools.loading.release(world, column.chunk);
        }
        self.left_out += u64::from(column.left_out);
        tools.give_column(column);
    }

    /// Reads, removes or adds the next entities.
    pub fn change_entities<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        world: &mut impl WorldAccess,
    ) -> Result<(), WorldError> {
        let Some(work) = &mut self.entities else {
            return Ok(());
        };
        match work.step(world, &tools.memory, &self.missing) {
            Err(WorldError::NotLoaded(_)) => {
                self.loads = true;
                self.waits_to_read = true;
            }
            result => result?,
        }
        self.go_on_with_entities(tools);
        Ok(())
    }

    /// Takes the entities back after a job.
    pub fn changed_entities<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        mut job: EntityJob,
        result: Result<(), Failure>,
    ) {
        self.jobs -= 1;
        self.recorder = job.recorder.take();
        if let Err(failure) = result {
            self.end_early(tools, End::Failed(failure));
        }
        if let Some(work) = &mut self.entities {
            work.done(job, self.end.is_some());
        }
        self.record(tools);
    }

    /// Has the next job for the entities done, if it is time for it.
    pub fn go_on_with_entities<E: Executor>(&mut self, tools: &Tools<E>) {
        let blocks_are_done = self.blocks_are_done();
        let Some(work) = &mut self.entities else {
            return;
        };
        if self.search.is_none() {
            work.search_is_done();
        }
        if work.lets_blocks_change() && blocks_are_done {
            if self.limit_reached {
                work.end();
            } else {
                work.blocks_are_done();
            }
        }
        if self.recorded && self.recorder.is_none() {
            return;
        }
        if let Some(job) = work.job(&mut self.recorder, self.allowed.as_ref()) {
            self.jobs += 1;
            tools.run(self.id, self.urgency, || {
                let (job, result) = job.run();
                Content::Entities(Box::new(job), result)
            });
        }
    }

    /// Ends the edit before it is complete. What waits is dropped; jobs come back first.
    pub fn end_early<E: Executor>(&mut self, tools: &mut Tools<E>, end: End) {
        if matches!(
            end,
            End::Stopped | End::Failed(Failure::World(_) | Failure::Record(_))
        ) {
            // Nothing more can be written, not even what guests have seen.
            self.guests.clear();
        }
        self.wanted.clear();
        if self.end.is_none() && !self.closing {
            self.end = Some(end);
            self.cancelled.store(true, Relaxed);
        }
        if let Some(work) = &mut self.entities {
            work.end();
        }
        if let Some(till) = &mut self.till {
            till.revoke();
        }
        // They come back at once.
        self.go_on(tools);
        self.drop_waiting(tools);
        self.go_on_with_entities(tools);
    }

    /// Drops what waits, but not what a guest may have built upon.
    fn drop_waiting<E: Executor>(&mut self, tools: &mut Tools<E>) {
        let unpaid = self.till.iter_mut().flat_map(|till| till.waiting.drain(..));
        for column in self.arrived.drain(..).flatten().chain(unpaid) {
            tools.give_column(column);
        }
        let to_record = std::mem::take(&mut self.to_record).into_iter();
        let (to_record, dropped) = to_record.partition(|column| self.has_guest_at(column.chunk));
        self.to_record = to_record;
        for column in dropped {
            if let Some(till) = &mut self.till {
                till.drop_paid(&column);
            }
            tools.give_column(column);
        }
        let ready = std::mem::take(&mut self.ready).into_iter();
        let (ready, mut dropped): (Vec<_>, Vec<_>) =
            ready.partition(|column| self.has_guest_at(column.chunk));
        self.ready = ready.into();
        for at in 0..self.corrections.len() {
            let column = &mut self.corrections[at].column;
            let column = column.take();
            match column {
                Some(column) if !self.has_guest_at(column.chunk) => dropped.push(column),
                column => self.corrections[at].column = column,
            }
        }
        for column in dropped {
            self.note_unwritten(&column);
            tools.give_column(column);
        }
        let corrected = self.corrections.iter().filter_map(|c| c.column.as_ref());
        let left = self.ready.iter().chain(&self.to_record).chain(corrected);
        self.queued_units = left.map(Column::units_left).sum();
    }

    /// Whether nothing is left to do but to close it.
    pub fn is_over(&self) -> bool {
        let has_entities = self.entities.as_ref().is_some_and(|work| !work.is_over());
        self.blocks_are_done() && !has_entities && !self.closing
    }

    /// Whether there is nothing more to do for the blocks.
    fn blocks_are_done(&self) -> bool {
        let is_written = self.search.is_none()
            && self.sequenced == self.chunks
            && self.written_chunks() == self.counted_chunks;
        let has_ended = self.end.is_some() && self.ready.is_empty() && self.to_record.is_empty();
        let done = has_ended || is_written;
        done && self.jobs == 0 && self.corrections.is_empty()
    }

    /// Gives all memory back. Answers the summary, or `None` if the recorder has to finish first.
    pub fn close<E: Executor>(&mut self, tools: &mut Tools<E>) -> Option<Summary> {
        let search = self.search.take().map(|search| search.columns);
        for (_, column) in self.window.drain().chain(search.unwrap_or_default()) {
            tools.give_old(column);
        }
        for column in self.area_columns.drain(..) {
            tools.give_old(column);
        }
        match self.shelf.take() {
            // Freeing so much and deleting the file takes a while.
            Some(shelf) => {
                let area = self.area.take();
                tools
                    .executor
                    .run(Urgency::Bulk, move || drop((area, shelf)));
            }
            None => tools.give_area(self.area.take()),
        }
        let unpaid = self.till.take().map(|till| till.close());
        let summary = Summary {
            unpaid: unpaid.unwrap_or_default(),
            end: match self.end.clone() {
                Some(end) => end,
                None if self.limit_reached => End::LimitReached,
                None => End::Done,
            },
            changed: self.changed,
            entities: self.entities.as_ref().map_or(0, |work| work.changed),
            left_out: self.left_out + self.entities.as_ref().map_or(0, |work| work.left_out),
            not_loaded: self.not_loaded.len() as u64,
            took_ns: tools.executor.now_ns() - self.started_ns,
        };
        let Some(recorder) = self.recorder.take() else {
            return Some(summary);
        };
        self.closing = true;
        let unwritten = std::mem::take(&mut self.unwritten);
        tools.run(self.id, self.urgency, move || {
            Content::Closed(close(recorder, summary, &unwritten))
        });
        None
    }

    pub fn progress(&self, now_ns: u64) -> Progress {
        let (done, chunks) = match &self.search {
            Some(search) => (search.seen, self.plan.len()),
            None => (self.written_chunks(), self.chunks),
        };
        Progress {
            id: self.id,
            session: self.session,
            is_reading: self.search.is_some(),
            changed: self.changed,
            done: done.min(chunks),
            chunks,
            running_ns: now_ns - self.started_ns,
        }
    }
}

/// Whether two contents are equal. The server gives an unchanged section with the same palette
/// again, so the slow comparison is rare.
fn is_same(one: &SectionContent, two: &SectionContent) -> bool {
    fn section<T: Copy + Eq>(one: &Section<T>, two: &Section<T>) -> bool {
        one.palette() == two.palette() && one.indices() == two.indices() || one == two
    }
    let biomes = match (&one.biomes, &two.biomes) {
        (Some(one), Some(two)) => section(one, two),
        _ => true,
    };
    biomes && section(&one.blocks, &two.blocks) && one.block_entities == two.block_entities
}
