//! The engine in a simulated world: results, order, budget, limits and memory. Time passes only
//! through what reading and writing cost, and jobs run only when a test says so.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::rc::Rc;
use std::sync::{Arc, LazyLock, Mutex};

use crate::common::biome::BiomeId;
use crate::common::nbt::{Compound, EncodedCompound, Tag};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos, SectionPos};
use crate::common::section::{BlockEntity, BlockSet, SectionContent};
use crate::common::state::{StateId, StateSet, StateTable};
use crate::common::testing::{Rng, side_by_side};
use crate::engine::{
    Allowed, Change, Edit, End, Engine, EntityChange, EntityTruth, Executor, Failure, Finished,
    Forbidden, Lack, Memory, Piece, RecordError, Recorder, SessionId, Settings, Summary, Urgency,
};
use crate::mask::{Mask, States};
use crate::op::{BlockOperation, ColumnOperation, EntityOperation, Fill, Operation, Reach};
use crate::pattern::named::SetBiome;
use crate::pattern::{self, Single};
use crate::sim::{SimClock, SimExecutor, SimWorld, landscape, states};
use crate::world::{Entity, OldWorld, WorldError};

mod foreign;
mod guests;
mod loading;
mod pieces;
mod placement;
mod rehearsals;
mod search;
mod stamped;
mod transforms;
mod updating;
mod waiting;

const HEIGHTS: RangeInclusive<i32> = 0..=3;

struct Shared<const SMALL: bool>(Rc<SimExecutor<SMALL>>);

impl<const SMALL: bool> Executor for Shared<SMALL> {
    const PIECE: Piece = SimExecutor::<SMALL>::PIECE;
    fn workers(&self) -> usize {
        self.0.workers()
    }
    fn run(&self, urgency: Urgency, job: impl FnOnce() + Send + 'static) {
        self.0.run(urgency, job);
    }
    fn run_pieces(&self, urgency: Urgency, job: impl FnMut(u64) -> bool + Send + 'static) {
        self.0.run_pieces(urgency, job);
    }
    fn help(&self) -> bool {
        self.0.help()
    }
    fn now_ns(&self) -> u64 {
        self.0.now_ns()
    }
}

/// An engine in a world. With `SMALL` pieces it works as in the WASM build.
struct Simulation<const SMALL: bool> {
    engine: Engine<Shared<SMALL>>,
    executor: Rc<SimExecutor<SMALL>>,
    memory: Arc<Memory>,
    world: SimWorld,
    clock: SimClock,
    longest_ns: u64,
}

type Sim = Simulation<false>;

impl<const SMALL: bool> Simulation<SMALL> {
    fn new(workers: usize, seed: u64) -> Self {
        Self::with_memory(workers, seed, 256 << 20)
    }

    fn with_memory(workers: usize, seed: u64, bytes: usize) -> Self {
        Self::with(workers, seed, Memory::new(bytes))
    }

    fn with(workers: usize, seed: u64, memory: Memory) -> Self {
        let clock = SimClock::default();
        let executor = Rc::new(SimExecutor::new(workers, clock.clone(), seed));
        let memory = Arc::new(memory);
        let mut world = SimWorld::new(HEIGHTS, id("stone"), clock.clone());
        (world.read_ns, world.write_ns) = (8_000, 60);
        Self {
            engine: Engine::new(
                Shared(Rc::clone(&executor)),
                Arc::clone(&memory),
                Settings::default(),
            ),
            executor,
            memory,
            world,
            clock,
            longest_ns: 0,
        }
    }

    fn submit(&mut self, session: u128, urgency: Urgency, operation: Operation) {
        self.engine.submit(Edit {
            session: SessionId(session),
            urgency,
            operation,
            entities: None,
            limit: None,
            generate: true,
            allowed: None,
            forbidden: None,
            breaker: None,
            payment: None,
            recorder: None,
            updates: None,
        });
    }

    /// A slice, and then as many jobs as the workers manage until the next one.
    fn tick(&mut self, jobs: usize) {
        let start = self.clock.now_ns();
        self.engine.slice(&mut self.world, 30_000_000);
        self.longest_ns = self.longest_ns.max(self.clock.now_ns() - start);
        for _ in 0..jobs {
            self.executor.run_one();
        }
    }

    /// Ticks until everything is over and all memory is back.
    fn finish(&mut self) -> Vec<Finished> {
        let mut finished = Vec::new();
        for _ in 0..10_000 {
            self.tick(16);
            finished.extend(self.engine.take_finished());
            if self.engine.is_idle() {
                self.executor.run_all();
                assert_eq!(self.memory.used(), 0);
                return finished;
            }
        }
        panic!("the engine does not come to an end");
    }
}

static STATES: LazyLock<StateTable> = LazyLock::new(states);

fn id(name: &str) -> StateId {
    STATES.parse(name).unwrap()
}

fn area(min: [i32; 3], max: [i32; 3]) -> BlockBox {
    let [a, b] = [min, max].map(|[x, y, z]| BlockPos::new(x, y, z));
    BlockBox::new(a, b)
}

fn blocks(area: BlockBox) -> impl Iterator<Item = BlockPos> {
    let (a, b) = (area.min(), area.max());
    (a.y..=b.y).flat_map(move |y| {
        (a.z..=b.z).flat_map(move |z| (a.x..=b.x).map(move |x| BlockPos::new(x, y, z)))
    })
}

fn count(world: &SimWorld, area: BlockBox, state: StateId) -> usize {
    let states: StateSet = [state].into_iter().collect();
    let heights = area.section_heights();
    area.chunks()
        .flat_map(|chunk| heights.clone().map(move |y| chunk.section(y)))
        .map(|at| {
            let mut found = world.section(at).unwrap().blocks.matching(&states);
            found.intersect(&BlockSet::from_box(at, &area));
            found.count() as usize
        })
        .sum()
}

fn fill(area: BlockBox, from: Option<&str>, to: &str) -> Operation {
    let mask = from.map(|from| -> Box<dyn Mask> {
        Box::new(States::new([id(from)].into_iter().collect(), &STATES))
    });
    Operation::Block(Box::new(Fill {
        shape: Arc::new(area),
        mask,
        pattern: Box::new(Single(id(to))),
        shared: Arc::default(),
    }))
}

/// Dirt where the old block is not dirt but one at `offset` is.
#[derive(Debug)]
struct Spread {
    bounds: BlockBox,
    dirt: StateId,
    offset: [i32; 3],
    reach: Reach,
}

impl Spread {
    fn matches(&self, old: &dyn OldWorld, at: BlockPos) -> bool {
        self.bounds.contains(at) && old.state(at.offset(self.offset)) == Some(self.dirt)
    }

    fn put(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        let set: BlockSet = crate::common::pos::BlockIndex::all()
            .filter(|&index| self.matches(old, at.block(index)))
            .collect();
        new.blocks.fill_set(&set, id("sand"));
    }
}

impl BlockOperation for Spread {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }
    fn reach(&self) -> Reach {
        self.reach
    }
    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        self.put(at, old, new);
    }
}

impl ColumnOperation for Spread {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }
    fn reach(&self) -> Reach {
        self.reach
    }
    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        for section in new {
            self.put(at.section(section.y), old, section);
        }
    }
}

#[test]
fn every_way_through_the_world_gives_the_result_of_going_block_by_block() {
    let bounds = area([-20, 5, -40], [30, 40, 20]);
    let table: [([i32; 3], Reach); 7] = [
        ([0, 0, 0], Reach::NONE),
        ([1, -1, -1], Reach::blocks(1)),
        ([-16, 16, 16], Reach::blocks(16)),
        ([5, 23, 3], Reach::columns(5)),
        ([-35, 7, 20], Reach::blocks(35)),
        ([5, 0, -130], Reach::blocks(130)),
        ([40, 0, -33], Reach::area(area([20, 5, -73], [70, 40, -13]))),
    ];
    for (seed, (offset, reach)) in (0..).zip(table) {
        for (workers, column) in [(1, false), (8, false), (8, true)] {
            let mut sim = Sim::new(workers, seed);
            let mut rng = Rng::new(seed);
            let dirt = id("dirt");
            for at in blocks(bounds.grown(8)) {
                if rng.below(3) == 0 {
                    sim.world.set_state(at, dirt);
                }
            }
            let operation = Spread {
                bounds,
                dirt,
                offset,
                reach,
            };
            let mut expected = sim.world.clone();
            let sand = id("sand");
            for at in blocks(bounds).filter(|&at| operation.matches(&sim.world, at)) {
                expected.set_state(at, sand);
            }
            let operation = if column {
                Operation::Column(Box::new(operation))
            } else {
                Operation::Block(Box::new(operation))
            };
            sim.submit(1, Urgency::Bulk, operation);
            let finished = sim.finish();
            let changed = count(&expected, bounds, id("sand")) as u64;
            let summary = &finished[0].summary;
            assert_eq!((&summary.end, summary.changed), (&End::Done, changed));
            for at in blocks(bounds.grown(2)) {
                assert_eq!(sim.world.state(at), expected.state(at), "{offset:?} {at:?}");
            }
        }
    }
}

#[test]
fn a_later_edit_sees_the_result_of_the_earlier_one_where_they_overlap() {
    for seed in 0..10 {
        let mut sim = Sim::new(4, seed);
        let (one, two) = (
            area([0, 0, 0], [99, 40, 60]),
            area([50, 10, 30], [160, 63, 99]),
        );
        sim.submit(1, Urgency::Bulk, fill(one, None, "dirt"));
        sim.submit(2, Urgency::Bulk, fill(two, Some("dirt"), "sand"));
        let finished = sim.finish();
        let both = one.intersection(&two).unwrap();
        assert_eq!(finished.len(), 2);
        assert_eq!(
            count(&sim.world, one.union(&two), id("sand")) as u64,
            both.volume()
        );
        assert_eq!(count(&sim.world, both, id("sand")) as u64, both.volume());
    }
}

#[test]
fn a_brush_is_done_in_the_next_slice_while_a_huge_edit_runs() {
    let mut sim = Sim::new(1, 1);
    let huge = area([0, 0, 0], [399, 63, 399]);
    sim.submit(1, Urgency::Bulk, fill(huge, None, "dirt"));
    for _ in 0..10 {
        sim.tick(8);
    }
    // One where the huge edit is through, one where it has not been yet.
    let (behind, ahead) = (
        area([3, 3, 3], [12, 12, 12]),
        area([380, 3, 380], [389, 12, 389]),
    );
    for (session, brush) in [(2, behind), (3, ahead)] {
        sim.submit(session, Urgency::Interactive, fill(brush, None, "sand"));
        sim.engine.read_interactive(&mut sim.world);
        // It covers up to four chunks.
        for _ in 0..4 {
            sim.executor.run_one();
        }
        sim.tick(8);
        assert_eq!(count(&sim.world, brush, id("sand")), 1000);
        assert_eq!(sim.engine.take_finished().len(), 1);
    }
    sim.finish();
    assert_eq!(count(&sim.world, behind, id("sand")), 1000);
    // As if it had come before the huge edit.
    assert_eq!(count(&sim.world, ahead, id("dirt")), 1000);
}

#[test]
fn a_brush_waits_for_chunks_in_progress_and_nobody_waits_forever() {
    for seed in 0..20 {
        let mut sim = Sim::new(3, seed);
        let mut rng = Rng::new(seed);
        let bounds = area([0, 0, 0], [150, 15, 150]);
        for session in 0..30 {
            let mut place = || i32::try_from(rng.below(140)).unwrap();
            let (x, z) = (place(), place());
            let brush = area([x, 9, z], [x + 20, 14, z + 20]);
            if session % 3 == 0 {
                sim.submit(session, Urgency::Bulk, fill(bounds, None, "dirt"));
            } else {
                sim.submit(session, Urgency::Interactive, fill(brush, None, "sand"));
            }
            sim.tick(4);
        }
        assert!(!sim.engine.is_idle());
        sim.finish();
        let left = count(&sim.world, bounds, id("stone"));
        assert_eq!(left, 0, "seed {seed}");
    }
}

#[test]
fn a_slice_keeps_its_budget_and_brushes_leave_a_quarter_to_others() {
    let mut sim = Sim::new(4, 1);
    let bounds = area([0, 0, 0], [799, 63, 799]);
    sim.submit(1, Urgency::Bulk, fill(bounds, None, "dirt"));
    for _ in 0..5 {
        sim.tick(40);
    }
    let huge = |sim: &Sim| {
        let mut all = sim.engine.progress();
        all.find(|p| p.session == SessionId(1)).unwrap().changed
    };
    let before = huge(&sim);
    for tick in 0..20 {
        // Far more than fits into a tick.
        for session in 0..10 {
            let x = 1000 + 100 * i32::try_from(session).unwrap();
            let to = if tick % 2 == 0 { "sand" } else { "dirt" };
            let brush = area([x, 0, tick * 50], [x + 40, 40, tick * 50 + 40]);
            sim.submit(2 + session, Urgency::Interactive, fill(brush, None, to));
        }
        sim.tick(200);
    }
    let written = huge(&sim) - before;
    // Twenty quarters of 8 ms at 60 ns per block.
    assert!((500_000..800_000).contains(&written), "{written}");
    let section_ns = 4096 * 60;
    assert!(
        sim.longest_ns <= 8_000_000 + section_ns,
        "{}",
        sim.longest_ns
    );
}

#[test]
fn slow_ticks_make_an_edit_step_back() {
    let mut sim = Sim::new(4, 1);
    sim.submit(
        1,
        Urgency::Bulk,
        fill(area([0, 0, 0], [799, 63, 799]), None, "dirt"),
    );
    for _ in 0..20 {
        sim.engine.slice(&mut sim.world, 0);
        sim.executor.run_all();
    }
    let start = sim.clock.now_ns();
    sim.engine.slice(&mut sim.world, 0);
    let took = sim.clock.now_ns() - start;
    assert!((500_000..1_300_000).contains(&took), "{took}");
}

#[test]
fn a_brush_is_not_slower_after_slow_ticks() {
    let mut sim = Sim::new(4, 1);
    let huge = area([0, 0, 0], [799, 63, 799]);
    sim.submit(1, Urgency::Bulk, fill(huge, None, "dirt"));
    for _ in 0..20 {
        sim.engine.slice(&mut sim.world, 0);
        sim.executor.run_all();
    }
    let brush = area([700, 0, 700], [731, 31, 731]);
    sim.submit(2, Urgency::Interactive, fill(brush, None, "sand"));
    sim.engine.read_interactive(&mut sim.world);
    sim.executor.run_all();
    let start = sim.clock.now_ns();
    sim.engine.slice(&mut sim.world, 0);
    assert_eq!(count(&sim.world, brush, id("sand")), 32 * 32 * 32);
    assert!(sim.clock.now_ns() - start < 4_000_000);
}

#[test]
fn bulk_edits_of_two_sessions_share_the_time() {
    let mut sim = Sim::new(4, 1);
    // One changes four sections of a chunk, the other one.
    let one = area([0, 0, 0], [799, 63, 799]);
    let two = area([2000, 0, 0], [2799, 15, 799]);
    sim.submit(1, Urgency::Bulk, fill(one, None, "dirt"));
    sim.submit(2, Urgency::Bulk, fill(two, None, "dirt"));
    for _ in 0..30 {
        sim.tick(64);
    }
    let changed: Vec<_> = sim.engine.progress().map(|p| p.changed * 60).collect();
    let half = 30 * 8_000_000 / 2;
    assert!(
        changed.iter().all(|&ns| ns > half / 2 && ns < half * 5 / 4),
        "{changed:?}"
    );
}

#[test]
fn cancel_keeps_what_is_written_and_drops_what_waits() {
    let mut sim = Sim::new(4, 1);
    let bounds = area([0, 0, 0], [799, 63, 799]);
    sim.submit(1, Urgency::Bulk, fill(bounds, None, "dirt"));
    sim.submit(
        2,
        Urgency::Bulk,
        fill(area([0, 0, 0], [9, 9, 9]), None, "sand"),
    );
    for _ in 0..10 {
        sim.tick(8);
    }
    sim.submit(1, Urgency::Bulk, fill(bounds, None, "sand"));
    sim.engine.cancel(SessionId(1));
    let finished = sim.finish();
    let cancelled: Vec<_> = finished
        .iter()
        .filter(|f| f.session == SessionId(1))
        .collect();
    assert!(cancelled.len() == 2 && cancelled.iter().all(|f| f.summary.end == End::Cancelled));
    let changed: u64 = cancelled.iter().map(|f| f.summary.changed).sum();
    assert!(changed > 100_000);
    let kept = count(&sim.world, bounds, id("dirt")) + 1000;
    assert_eq!(kept as u64, changed);
}

#[test]
fn a_limit_ends_the_edit_at_the_same_block_for_any_workers() {
    let bounds = area([-9, 3, -9], [90, 50, 90]);
    let run = |workers, seed| {
        let mut sim = Sim::new(workers, seed);
        let operation = fill(bounds, None, "dirt");
        sim.engine.submit(Edit {
            session: SessionId(1),
            urgency: Urgency::Bulk,
            operation,
            entities: None,
            limit: Some(123_456),
            generate: true,
            allowed: None,
            forbidden: None,
            breaker: None,
            payment: None,
            recorder: None,
            updates: None,
        });
        let summary = sim.finish().remove(0).summary;
        assert_eq!((summary.end, summary.changed), (End::LimitReached, 123_456));
        let dirt = Some(id("dirt"));
        blocks(bounds)
            .filter(|&at| sim.world.state(at) == dirt)
            .collect::<Vec<_>>()
    };
    let one = run(1, 0);
    assert_eq!(one.len(), 123_456);
    assert!((1..5).all(|seed| run(8, seed) == one));
}

#[test]
fn a_stop_ends_everything_once_the_jobs_are_back() {
    let mut sim = Sim::new(4, 1);
    for session in 1..4 {
        let bounds = area([0, 0, 0], [799, 63, 799]);
        sim.submit(session, Urgency::Bulk, fill(bounds, None, "dirt"));
        sim.submit(session, Urgency::Bulk, fill(bounds, None, "sand"));
    }
    sim.tick(3);
    sim.engine.end_all(&End::Stopped);
    assert!(!sim.engine.is_idle());
    sim.executor.run_all();
    sim.engine.settle();
    assert!(sim.engine.is_idle());
    let finished = sim.engine.take_finished();
    assert_eq!(finished.len(), 6);
    assert!(finished.iter().all(|f| f.summary.end == End::Stopped));
    assert_eq!(sim.memory.used(), 0);
}

#[test]
fn chunks_that_cannot_be_loaded_are_left_out_and_counted() {
    let mut sim = Sim::new(4, 1);
    let bounds = area([0, 0, 0], [79, 15, 79]);
    sim.world.set_broken(ChunkPos::new(2, 3));
    sim.submit(1, Urgency::Bulk, fill(bounds, None, "dirt"));
    // Another one goes while its content waits.
    sim.tick(100);
    sim.world.set_broken(ChunkPos::new(4, 4));
    let summary = sim.finish().remove(0).summary;
    assert_eq!((summary.end, summary.not_loaded), (End::Done, 2));
    assert_eq!(summary.changed, bounds.volume() - 2 * 4096);
    sim.submit(
        1,
        Urgency::Bulk,
        fill(area([0, 900, 0], [9, 999, 9]), None, "dirt"),
    );
    assert_eq!(sim.finish()[0].summary.changed, 0);
}

/// Allows only the blocks of a box, and nobody may ask about those from x = 80 on.
#[derive(Debug)]
struct Inside(BlockBox);

impl Allowed for Inside {
    fn retain(&self, at: SectionPos, set: &mut BlockSet) {
        assert!(at.x < 5, "nothing changes there");
        set.intersect(&BlockSet::from_box(at, &self.0));
    }
}

#[test]
fn what_is_not_allowed_stays_and_is_counted() {
    let mut sim = Sim::new(4, 1);
    let (bounds, allowed) = (
        area([0, 0, 0], [99, 20, 40]),
        area([10, 5, 3], [50, 30, 60]),
    );
    // Only what would change counts.
    sim.submit(
        1,
        Urgency::Bulk,
        fill(area([48, 0, 0], [99, 20, 40]), None, "dirt"),
    );
    sim.finish();
    // The same holds in chunks that have to be loaded or generated first.
    sim.world.set_loaded(ChunkPos::new(1, 1), false);
    sim.world.set_never_generated(ChunkPos::new(3, 2));
    sim.engine.submit(Edit {
        session: SessionId(1),
        urgency: Urgency::Bulk,
        operation: fill(bounds, None, "dirt"),
        entities: None,
        limit: None,
        generate: true,
        allowed: Some(Box::new(Inside(allowed))),
        forbidden: None,
        breaker: None,
        payment: None,
        recorder: None,
        updates: None,
    });
    let summary = sim.finish().remove(0).summary;
    let asked = area([0, 0, 0], [47, 20, 40]);
    let inside = asked.intersection(&allowed).unwrap().volume();
    assert_eq!((summary.end, summary.changed), (End::Done, inside));
    assert_eq!(summary.left_out, asked.volume() - inside);
    let is_dirt = |&at: &BlockPos| sim.world.state(at) == Some(id("dirt"));
    assert!(blocks(asked).all(|at| is_dirt(&at) == allowed.contains(at)));
}

/// Lava and dirt in turns, as a pattern makes them that knows of no list.
#[derive(Debug)]
struct Turns(BlockBox);

impl BlockOperation for Turns {
    fn bounds(&self) -> BlockBox {
        self.0
    }
    fn reach(&self) -> Reach {
        Reach::NONE
    }
    fn compute(&self, at: SectionPos, _: &dyn OldWorld, new: &mut SectionContent) {
        for index in crate::common::pos::BlockIndex::all() {
            let block = at.block(index);
            if self.0.contains(block) {
                let state = if block.x % 2 == 0 { "lava" } else { "dirt" };
                new.blocks.set(index, id(state));
            }
        }
    }
}

/// Adds these entities.
#[derive(Debug)]
struct Falling(Vec<Entity>);

impl EntityOperation for Falling {
    fn removed(&mut self) -> Result<Vec<Entity>, RecordError> {
        Ok(Vec::new())
    }

    fn added(&mut self) -> Result<Vec<Entity>, RecordError> {
        Ok(std::mem::take(&mut self.0))
    }
}

#[test]
fn forbidden_blocks_are_left_out_wherever_they_come_from() {
    let falling = |uuid: u128, name: &str| {
        let mut block = Compound::new();
        block.insert("Name", Tag::String(format!("minecraft:{name}")));
        let mut data = Compound::new();
        data.insert("id", Tag::String("minecraft:falling_block".to_owned()));
        data.insert("BlockState", Tag::Compound(block));
        Entity {
            uuid,
            pos: [1.5; 3],
            data: EncodedCompound::new(&data).unwrap(),
        }
    };
    let mut sim = Sim::new(4, 1);
    let bounds = area([0, 0, 0], [20, 20, 20]);
    let place = BlockPos::new(4, 3, 3);
    sim.world.set_state(place, id("lava"));
    let states = Arc::new(states());
    let lava = states.find("lava").unwrap();
    let all = states.block(lava).states();
    let forbidden = Forbidden::new(all.filter_map(|n| states.state(n)).collect(), states);
    sim.engine.submit(Edit {
        session: SessionId(1),
        urgency: Urgency::Bulk,
        operation: Operation::Block(Box::new(Turns(bounds))),
        entities: Some(Box::new(Falling(vec![
            falling(1, "sand"),
            falling(2, "lava"),
        ]))),
        limit: None,
        generate: true,
        allowed: None,
        forbidden,
        breaker: None,
        payment: None,
        recorder: None,
        updates: None,
    });
    let summary = sim.finish().remove(0).summary;
    let world = &sim.world;
    let is = |state| blocks(bounds).filter(move |at| world.state(*at) == Some(id(state)));
    assert_eq!(is("lava").collect::<Vec<_>>(), [place]);
    let missing = &summary.unpaid[0];
    assert_eq!(
        (&*missing.name, missing.why),
        ("minecraft:lava", Lack::Forbidden)
    );
    assert_eq!(missing.count, is("stone").count() as u64);
    assert_eq!(summary.changed, is("dirt").count() as u64);
    assert_eq!((summary.entities, summary.left_out), (1, 1));
}

/// One block after the other, along x.
#[derive(Debug)]
struct Line([StateId; 8]);

impl BlockOperation for Line {
    fn bounds(&self) -> BlockBox {
        area([0, 0, 0], [7, 0, 0])
    }
    fn reach(&self) -> Reach {
        Reach::NONE
    }
    fn compute(&self, at: SectionPos, _: &dyn OldWorld, new: &mut SectionContent) {
        for index in crate::common::pos::BlockIndex::all() {
            let block = at.block(index);
            if self.bounds().contains(block) {
                new.blocks
                    .set(index, self.0[usize::try_from(block.x).unwrap()]);
            }
        }
    }
}

#[test]
fn forbidden_water_comes_in_no_other_block_either() {
    let [wet, dry] = ["true", "false"].map(|is| id(&format!("spruce_stairs[waterlogged={is}]")));
    let states = Arc::new(states());
    let water = states.block(states.find("water").unwrap()).states();
    let water = water.filter_map(|number| states.state(number)).collect();
    let mut sim = Sim::new(4, 1);
    // What is there, what is to come and what comes of it.
    let cases = [
        ("stone", wet, dry),
        ("water", wet, wet),
        ("spruce_stairs[waterlogged=true]", wet, wet),
        ("spruce_stairs[waterlogged=false]", wet, dry),
        ("stone", id("kelp"), id("stone")),
        ("water", id("kelp"), id("kelp")),
        ("stone", id("water"), id("stone")),
        ("stone", dry, dry),
    ];
    for (x, (old, ..)) in (0..).zip(&cases) {
        sim.world.set_state(BlockPos::new(x, 0, 0), id(old));
    }
    sim.engine.submit(Edit {
        session: SessionId(1),
        urgency: Urgency::Bulk,
        operation: Operation::Block(Box::new(Line(cases.map(|(_, new, _)| new)))),
        entities: None,
        limit: None,
        generate: true,
        allowed: None,
        forbidden: Forbidden::new(water, states),
        breaker: None,
        payment: None,
        recorder: None,
        updates: None,
    });
    let summary = sim.finish().remove(0).summary;
    for (x, (old, _, then)) in (0..).zip(cases) {
        let is = sim.world.state(BlockPos::new(x, 0, 0));
        assert_eq!(is, Some(then), "{x}: on {old}");
    }
    let [missing] = &summary.unpaid[..] else {
        panic!("{:?}", summary.unpaid)
    };
    assert_eq!((&*missing.name, missing.count), ("minecraft:water", 4));
    assert_eq!(summary.changed, 4);
}

#[test]
fn a_mask_sees_the_light_before_the_edit() {
    let context = landscape(1).1;
    let mut sim = Simulation::<false>::new(2, 3);
    let area = area([-20, 0, -20], [40, 47, 40]);
    let lit: Vec<_> = blocks(area)
        .filter(|at| (at.x * 7 + at.y + at.z) % 40 == 0)
        .collect();
    for &at in &lit {
        sim.world.set_light(at, 3, 12);
    }
    let fill = Fill {
        shape: Arc::new(area),
        mask: Some(crate::mask::parse("#blocklight[12][12]", &context).unwrap()),
        pattern: pattern::parse("glass", &context).unwrap(),
        shared: Arc::clone(&context.shared),
    };
    sim.submit(1, Urgency::Bulk, Operation::Block(Box::new(fill)));
    let summary = sim.finish().remove(0).summary;
    assert_eq!(
        (summary.end, summary.changed),
        (End::Done, lit.len() as u64)
    );
    assert!(
        lit.iter()
            .all(|&at| sim.world.state(at) == Some(id("glass")))
    );
}

#[test]
fn changed_biomes_count_as_changes() {
    let mut sim = Sim::new(4, 1);
    let bounds = area([0, 0, 0], [40, 20, 9]);
    let desert = BiomeId::new(1).unwrap();
    let set = |limit| Edit {
        session: SessionId(1),
        urgency: Urgency::Bulk,
        operation: Operation::Block(Box::new(Fill {
            shape: Arc::new(bounds),
            mask: None,
            pattern: Box::new(SetBiome(desert)),
            shared: Arc::default(),
        })),
        entities: None,
        limit,
        generate: true,
        allowed: None,
        forbidden: None,
        breaker: None,
        payment: None,
        recorder: None,
        updates: None,
    };
    sim.engine.submit(set(Some(5_000)));
    let summary = sim.finish().remove(0).summary;
    assert_eq!((summary.end, summary.changed), (End::LimitReached, 5_000));
    let count = |sim: &Sim| {
        let biome = |at: BlockPos| {
            let content = sim.world.section(at.section()).unwrap();
            content.biomes.as_ref().unwrap().get(at.index())
        };
        blocks(bounds).filter(|&at| biome(at) == desert).count()
    };
    assert_eq!(count(&sim), 5_000);
    sim.engine.submit(set(None));
    assert_eq!(sim.finish()[0].summary.changed, bounds.volume() - 5_000);
    // Nothing is left to do.
    sim.engine.submit(set(None));
    assert_eq!(sim.finish()[0].summary.changed, 0);
}

/// Panics in one of its sections.
#[derive(Debug)]
struct Faulty;

impl BlockOperation for Faulty {
    fn bounds(&self) -> BlockBox {
        area([0, 0, 0], [79, 15, 79])
    }
    fn reach(&self) -> Reach {
        Reach::NONE
    }
    fn compute(&self, at: SectionPos, _: &dyn OldWorld, _: &mut SectionContent) {
        assert!((at.x, at.z) != (3, 3), "as the test wants it");
    }
}

#[test]
fn a_panic_ends_only_its_own_edit() {
    let mut sim = Sim::new(4, 1);
    let bounds = area([0, 0, 0], [79, 15, 79]);
    sim.submit(1, Urgency::Bulk, Operation::Block(Box::new(Faulty)));
    sim.submit(2, Urgency::Bulk, fill(bounds, None, "dirt"));
    let mut finished = sim.finish();
    finished.sort_by_key(|f| f.session.0);
    assert_eq!(finished[0].summary.end, End::Failed(Failure::Panicked));
    assert_eq!(finished[1].summary.changed, bounds.volume());
}

/// Gives the block at 0, 0, 0 other data.
#[derive(Debug)]
struct NewData;

impl BlockOperation for NewData {
    fn bounds(&self) -> BlockBox {
        area([0, 0, 0], [0, 0, 0])
    }
    fn reach(&self) -> Reach {
        Reach::NONE
    }
    fn compute(&self, _: SectionPos, _: &dyn OldWorld, new: &mut SectionContent) {
        let mut data = Compound::new();
        data.insert("lit".to_owned(), Tag::Byte(1));
        new.block_entities.push(BlockEntity {
            block: BlockPos::new(0, 0, 0).index(),
            data: EncodedCompound::new(&data).unwrap(),
        });
    }
}

#[test]
fn a_block_of_which_only_the_data_changes_counts() {
    let mut sim = Sim::new(1, 1);
    for changed in [1, 0] {
        sim.submit(1, Urgency::Bulk, Operation::Block(Box::new(NewData)));
        assert_eq!(sim.finish()[0].summary.changed, changed);
    }
}

#[derive(Debug, Default)]
struct Log {
    /// Old states of the blocks that change.
    old: HashMap<BlockPos, StateId>,
    corrected: usize,
    flushed: usize,
    finished: Option<Summary>,
    unwritten: Vec<SectionPos>,
}

#[derive(Debug)]
struct TestRecorder {
    log: Arc<Mutex<Log>>,
    fail_after: usize,
}

impl Recorder for TestRecorder {
    fn record(&mut self, chunk: ChunkPos, sections: &[Change<'_>]) -> Result<(), RecordError> {
        self.fail_after = self
            .fail_after
            .checked_sub(1)
            .ok_or(RecordError::DiskFull)?;
        let mut log = self.log.lock().unwrap();
        for Change { old, new } in sections {
            for index in crate::common::pos::BlockIndex::all() {
                if new.blocks.get(index) != StateId::KEEP {
                    let at = chunk.section(new.y).block(index);
                    assert_eq!(log.old.insert(at, old.blocks.get(index)), None);
                }
            }
        }
        Ok(())
    }

    fn correct(&mut self, chunk: ChunkPos, old: &[SectionContent]) -> Result<(), RecordError> {
        let mut log = self.log.lock().unwrap();
        log.corrected += 1;
        for section in old {
            for index in crate::common::pos::BlockIndex::all() {
                let at = chunk.section(section.y).block(index);
                if let Some(known) = log.old.get_mut(&at) {
                    *known = section.blocks.get(index);
                }
            }
        }
        Ok(())
    }

    fn record_entities(&mut self, _: EntityChange, _: &[Entity]) -> Result<(), RecordError> {
        unreachable!("the history's own tests are about entities")
    }

    fn correct_entities(&mut self, _: EntityChange, _: &[EntityTruth]) -> Result<(), RecordError> {
        unreachable!("the history's own tests are about entities")
    }

    fn flush(&mut self) -> Result<(), RecordError> {
        self.log.lock().unwrap().flushed += 1;
        Ok(())
    }

    fn finish(&mut self, summary: &Summary, unwritten: &[SectionPos]) -> Result<(), RecordError> {
        let mut log = self.log.lock().unwrap();
        log.finished = Some(summary.clone());
        log.unwritten = unwritten.to_vec();
        Ok(())
    }
}

fn recorded<const SMALL: bool>(
    sim: &mut Simulation<SMALL>,
    operation: Operation,
    fail_after: usize,
) -> Arc<Mutex<Log>> {
    let log = Arc::new(Mutex::new(Log::default()));
    sim.engine.submit(Edit {
        session: SessionId(1),
        urgency: Urgency::Bulk,
        operation,
        entities: None,
        limit: None,
        generate: true,
        allowed: None,
        forbidden: None,
        breaker: None,
        payment: None,
        recorder: Some(Box::new(TestRecorder {
            log: Arc::clone(&log),
            fail_after,
        })),
        updates: None,
    });
    log
}

#[test]
fn the_recorder_knows_the_true_old_content_before_the_world_changes() {
    let bounds = area([0, 0, 0], [47, 15, 47]);
    let all: Vec<_> = blocks(bounds).collect();
    let mut corrected = 0;
    for seed in 0..6 {
        let mut sim = Sim::new(4, seed);
        sim.world.write_ns = 2_500;
        let mut rng = Rng::new(seed);
        let log = recorded(&mut sim, fill(bounds, Some("stone"), "sand"), usize::MAX);
        let mut replaced: HashMap<BlockPos, StateId> = HashMap::new();
        while !sim.engine.is_idle() {
            let before = sim.world.clone();
            sim.tick(2);
            for &at in &all {
                let old = before.state(at).unwrap();
                if sim.world.state(at) != Some(old) {
                    replaced.entry(at).or_insert(old);
                    let known = log.lock().unwrap().old.contains_key(&at);
                    assert!(known, "{at:?} changed before it was recorded");
                }
            }
            // Others build meanwhile; with some seeds in one place all the time.
            for _ in 0..3 {
                let at = all[rng.below(u32::try_from(all.len()).unwrap()) as usize];
                sim.world.set_state(at, id("dirt"));
            }
            let state = if rng.below(2) == 0 { "dirt" } else { "oak_log" };
            if seed % 2 == 0 {
                sim.world.set_state(BlockPos::new(40, 3, 40), id(state));
            }
        }
        let log = log.lock().unwrap();
        for (at, old) in &replaced {
            assert_eq!(log.old.get(at), Some(old), "seed {seed} {at:?}");
        }
        assert!(log.flushed > 0 && replaced.len() > 30_000);
        assert_eq!(
            log.finished.as_ref().map(|s| s.end.clone()),
            Some(End::Done)
        );
        corrected += log.corrected;
    }
    assert!(corrected > 0);
}

#[test]
fn a_chunk_that_waits_for_its_correction_holds_up_only_edits_that_need_it() {
    let mut sim = Sim::new(4, 1);
    let bounds = area([0, 0, 0], [15, 15, 63]);
    let log = recorded(&mut sim, fill(bounds, Some("stone"), "sand"), usize::MAX);
    let first = area([0, 0, 0], [15, 15, 15]);
    sim.submit(2, Urgency::Bulk, fill(first, Some("sand"), "oak_log"));
    sim.tick(0);
    let (built, behind) = (BlockPos::new(3, 3, 3), BlockPos::new(3, 3, 60));
    sim.world.set_state(built, id("dirt"));
    // One slice sends all to the recorder, the next one writes.
    for _ in 0..2 {
        sim.executor.run_all();
        sim.tick(0);
    }
    assert_eq!(sim.world.state(built), Some(id("dirt")));
    assert_eq!(sim.world.state(behind), Some(id("sand")));
    sim.finish();
    assert_eq!(log.lock().unwrap().corrected, 1);
    assert_eq!(log.lock().unwrap().old[&built], id("dirt"));
    assert_eq!(sim.world.state(built), Some(id("oak_log")));
}

/// Puts the blocks that a formula gives.
fn formula(area: BlockBox, text: &str) -> Operation {
    let context = landscape(1).1;
    Operation::Block(Box::new(Fill {
        shape: Arc::new(area),
        mask: None,
        pattern: pattern::parse(text, &context).unwrap(),
        shared: context.shared,
    }))
}

#[test]
fn a_formula_that_fails_ends_the_edit_and_nothing_of_it_is_written() {
    // 3 is dirt. The rows run along z, so the last ones fail.
    let bounds = area([0, 0, 0], [799, 15, 79]);
    for (workers, text) in [
        (1, "=x<600?3:megabuf(-1)"),
        (8, "=x<600?3:megabuf(-1)"),
        (8, "=x<600?3:gmegabuf(-1)"),
    ] {
        let mut sim = Sim::new(workers, 1);
        let log = recorded(&mut sim, formula(bounds, text), usize::MAX);
        let summary = sim.finish().remove(0).summary;
        let End::Failed(Failure::Formula(failure)) = &summary.end else {
            panic!("{summary:?}");
        };
        assert_eq!(failure.text, text[1..]);
        assert!(summary.changed > 100_000);
        // The chunk of the first failure lies at 592 to 607.
        let before = area([0, 0, 0], [591, 15, 79]);
        assert_eq!(
            count(&sim.world, before, id("dirt")) as u64,
            summary.changed
        );
        assert_eq!(
            count(&sim.world, bounds, id("dirt")) as u64,
            summary.changed
        );
        let log = log.lock().unwrap();
        assert_eq!(log.finished.as_ref(), Some(&summary));
        for at in blocks(before).filter(|&at| sim.world.state(at) == Some(id("dirt"))) {
            assert_eq!(log.old.get(&at), Some(&id("stone")));
        }
    }
}

#[test]
fn a_failure_behind_the_limit_does_not_count() {
    let mut sim = Sim::new(1, 1);
    sim.engine.submit(Edit {
        session: SessionId(1),
        urgency: Urgency::Bulk,
        operation: formula(area([0, 0, 0], [399, 63, 15]), "=x<64?3:megabuf(-1)"),
        entities: None,
        limit: Some(1000),
        generate: true,
        allowed: None,
        forbidden: None,
        breaker: None,
        payment: None,
        recorder: None,
        updates: None,
    });
    // The first tick computes chunks before and behind the failure; the first one has enough.
    let summary = sim.finish().remove(0).summary;
    assert_eq!((summary.end, summary.changed), (End::LimitReached, 1000));
}

/// Every job on a thread of its own.
struct Threads(SimClock);

impl Executor for Threads {
    const PIECE: Piece = Piece::Column;
    fn workers(&self) -> usize {
        8
    }
    fn run(&self, _: Urgency, job: impl FnOnce() + Send + 'static) {
        std::thread::spawn(job);
    }
    fn now_ns(&self) -> u64 {
        self.0.now_ns()
    }
}

#[test]
fn shared_memory_gives_the_same_blocks_for_any_workers() {
    let bounds = area([-9, 3, -9], [90, 50, 90]);
    // Counts the blocks. A section has not a multiple of 3, so the order of the sections shows.
    let text = "=gmegabuf(0,gmegabuf(0)+1)%3<1?3:1";
    let dirt = |world: &SimWorld| -> Vec<_> {
        let dirt = Some(id("dirt"));
        blocks(bounds).map(|at| world.state(at) == dirt).collect()
    };
    let run = |workers, seed| {
        let mut sim = Sim::new(workers, seed);
        sim.submit(1, Urgency::Bulk, formula(bounds, text));
        assert_eq!(sim.finish()[0].summary.end, End::Done);
        dirt(&sim.world)
    };
    let one = run(1, 0);
    assert_eq!(
        one.iter().filter(|&&dirt| dirt).count() as u64,
        bounds.volume() / 3
    );
    assert!((1..5).all(|seed| run(8, seed) == one));

    let clock = SimClock::default();
    let mut world = SimWorld::new(HEIGHTS, id("stone"), clock.clone());
    let memory = Arc::new(Memory::new(256 << 20));
    let mut engine = Engine::new(Threads(clock), memory, Settings::default());
    engine.submit(Edit {
        session: SessionId(1),
        urgency: Urgency::Bulk,
        operation: formula(bounds, text),
        entities: None,
        limit: None,
        generate: true,
        allowed: None,
        forbidden: None,
        breaker: None,
        payment: None,
        recorder: None,
        updates: None,
    });
    while !engine.is_idle() {
        engine.slice(&mut world, 30_000_000);
        std::thread::yield_now();
    }
    let same = dirt(&world) == one;
    assert!(same, "real threads give other blocks");
}

#[test]
fn nothing_is_written_that_could_not_be_recorded() {
    let mut sim = Sim::new(4, 1);
    let bounds = area([0, 0, 0], [159, 40, 159]);
    let log = recorded(&mut sim, fill(bounds, None, "sand"), 20);
    let summary = sim.finish().remove(0).summary;
    let full = Failure::Record(RecordError::DiskFull);
    assert_eq!(summary.end, End::Failed(full));
    let log = log.lock().unwrap();
    assert_eq!(log.finished.as_ref(), Some(&summary));
    // What is recorded is written or named, and nothing else is written.
    let sand = Some(id("sand"));
    for at in blocks(bounds) {
        let written = sim.world.state(at) == sand;
        let recorded = log.old.contains_key(&at);
        let unwritten = log.unwritten.contains(&at.section());
        assert!(
            if written {
                recorded
            } else {
                !recorded || unwritten
            },
            "{at:?}"
        );
    }
    assert_ne!(log.unwritten, []);
}

#[test]
fn what_the_server_refuses_is_named_as_unwritten() {
    let mut sim = Sim::new(4, 1);
    let (refused, bounds) = (ChunkPos::new(1, 0), area([0, 0, 0], [31, 15, 15]));
    sim.world.refused.insert(refused);
    let log = recorded(&mut sim, fill(bounds, None, "sand"), usize::MAX);
    let end = sim.finish().remove(0).summary.end;
    let why = WorldError::Refused("not here".to_owned());
    assert_eq!(end, End::Failed(Failure::World(why)));
    assert_eq!(log.lock().unwrap().unwritten, [refused.section(0)]);
}

#[test]
fn a_lost_world_ends_the_edit() {
    let mut sim = Sim::new(4, 1);
    sim.submit(
        1,
        Urgency::Bulk,
        fill(area([0, 0, 0], [79, 15, 79]), None, "dirt"),
    );
    sim.tick(0);
    let lost = End::Failed(Failure::World(WorldError::Unloaded));
    sim.engine.end_all(&lost);
    assert_eq!(sim.finish()[0].summary.end, lost);
}

/// Runs an edit whose reach keeps old sections, and answers the most memory the engine took.
fn peak(length: i32, bytes: usize) -> usize {
    let mut sim = Sim::with_memory(4, 1, bytes);
    let mask: StateSet = [id("stone")].into_iter().collect();
    let bounds = area([0, 0, 0], [79, 63, length]);
    let operation = Fill {
        shape: Arc::new(bounds),
        mask: Some(Box::new(Wide(States::new(mask, &STATES)))),
        pattern: Box::new(Single(id("dirt"))),
        shared: Arc::default(),
    };
    sim.submit(1, Urgency::Bulk, Operation::Block(Box::new(operation)));
    let mut most = 0;
    while !sim.engine.is_idle() || most == 0 {
        sim.tick(16);
        most = most.max(sim.memory.used());
    }
    assert_eq!(count(&sim.world, bounds, id("stone")), 0);
    most
}

/// A mask that claims to read its neighbours.
#[derive(Debug)]
struct Wide(States);

impl Mask for Wide {
    fn reach(&self) -> Reach {
        Reach::blocks(1)
    }
    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        self.0.retain(at, old, set);
    }
}

#[test]
fn memory_stays_bounded_whatever_the_size_of_the_edit() {
    let chunk = 8 * 8192;
    assert_eq!(peak(400, 256 << 20), peak(1200, 256 << 20));
    let small = 30 * chunk;
    assert!(peak(400, small) <= small);
}
