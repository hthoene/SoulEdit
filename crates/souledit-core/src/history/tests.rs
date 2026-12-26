//! Undo and redo through the engine, with the history on a disk that fails when a test wants it.

use std::collections::HashSet;
use std::ops::RangeInclusive;
use std::rc::Rc;
use std::sync::Arc;

use crate::clipboard::{Clipboard, Copies, Copy, Room};
use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::nbt::{Compound, EncodedCompound, Limits, Tag, parse};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, ChunkPos, SectionPos};
use crate::common::section::{BlockEntity, BlockSet, Section, SectionContent};
use crate::common::state::{DataVersion, Fact, StateId, StateSet, StateTable, StateTableBuilder};
use crate::common::testing::{Rng, block_states, side_by_side};
use crate::engine::{
    Allowed, Edit, End, Engine, EntityChange, Executor, Failure, Memory, Piece, RecordError,
    Recorder, SessionId, Settings, Summary, Urgency,
};
use crate::history::{
    Direction, EditInfo, Folder, History, HistoryError, KeepLimits, Storage, Tables,
};
use crate::op::{BlockOperation, EntityOperation, Operation, Reach};
use crate::pattern::Single;
use crate::sim::{Renaming, SimClock, SimDisk, SimExecutor, SimWorld, states, states_of};
use crate::world::{Entity, OldWorld};

mod entities;
mod ledger;
mod old;
mod overlap;
mod paying;
mod rollback;

use Direction::{Redo, Undo};

const HEIGHTS: RangeInclusive<i32> = 0..=1;
const ALL: KeepLimits = KeepLimits {
    age_ms: u64::MAX,
    bytes: u64::MAX,
    edits: u64::MAX,
};

const ONE_ENTITY: Summary = Summary {
    end: End::Done,
    changed: 0,
    entities: 1,
    left_out: 0,
    not_loaded: 0,
    updated: 0,
    unpaid: Vec::new(),
    took_ns: 0,
};

struct Shared(Rc<SimExecutor>);

impl Executor for Shared {
    const PIECE: Piece = SimExecutor::<false>::PIECE;
    fn workers(&self) -> usize {
        self.0.workers()
    }
    fn run(&self, urgency: Urgency, job: impl FnOnce() + Send + 'static) {
        self.0.run(urgency, job);
    }
    fn now_ns(&self) -> u64 {
        self.0.now_ns()
    }
}

fn info(id: u128, bounds: BlockBox) -> EditInfo {
    EditInfo {
        id,
        player: 7,
        time_ms: 0,
        seed: 0,
        bounds,
        world: "minecraft:overworld".to_owned(),
        command: "//scatter".to_owned(),
    }
}

fn hash(seed: u64, at: BlockPos) -> Rng {
    let place = [at.x, at.y, at.z].map(|c| u64::from(c.cast_unsigned() & 0xffff));
    let mut rng = Rng::new(seed << 48 ^ place[0] << 32 ^ place[1] << 16 ^ place[2]);
    rng.next_u64();
    rng
}

fn data(number: u32) -> EncodedCompound {
    let text = format!("{{id:\"minecraft:chest\",Items:[{{Slot:0b,count:{number}}}]}}");
    let Ok(Tag::Compound(chest)) = parse(&text, Limits::of_bytes(1 << 16)) else {
        panic!("the text is a compound");
    };
    EncodedCompound::new(&chest).unwrap()
}

/// Puts blocks, chests and biomes on random places of a box, and other items into chests.
#[derive(Debug)]
struct Scatter {
    bounds: BlockBox,
    seed: u64,
    to: Vec<StateId>,
    chest: StateId,
}

impl BlockOperation for Scatter {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn reach(&self) -> Reach {
        Reach {
            biomes: true,
            ..Reach::NONE
        }
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        let world = &old.section(at).unwrap().blocks;
        let mut biomes = Section::uniform(BiomeId::KEEP);
        for block in BlockSet::from_box(at, &self.bounds).iter() {
            let mut rng = hash(self.seed, at.block(block));
            let is_chest = world.get(block) == self.chest;
            match rng.below(40) {
                0 => {
                    if !is_chest {
                        new.blocks.set(block, self.chest);
                    }
                    let data = data(rng.below(64));
                    new.block_entities.push(BlockEntity { block, data });
                }
                n @ 1..30 => {
                    let to = self.to[n as usize % self.to.len()];
                    new.blocks.set(block, to);
                }
                30..32 => biomes.set(block, BiomeId::new(rng.below(3)).unwrap()),
                _ => {}
            }
        }
        if self.seed.is_multiple_of(2) {
            new.biomes = Some(biomes);
        }
    }
}

type Cell = (StateId, Option<EncodedCompound>);

/// The world as plain lists, in the order of [`number`].
#[derive(Clone, PartialEq)]
struct Cells {
    blocks: Vec<Cell>,
    biomes: Vec<BiomeId>,
}

const EDGE: i32 = 32;

fn number(at: BlockPos) -> usize {
    usize::try_from((at.y * EDGE + at.z) * EDGE + at.x).unwrap()
}

fn all_blocks() -> impl Iterator<Item = BlockPos> {
    (0..EDGE)
        .flat_map(|y| (0..EDGE).flat_map(move |z| (0..EDGE).map(move |x| BlockPos::new(x, y, z))))
}

fn all_sections() -> impl Iterator<Item = SectionPos> {
    let chunks = (0..2).flat_map(|x| (0..2).map(move |z| ChunkPos::new(x, z)));
    chunks.flat_map(|chunk| HEIGHTS.map(move |y| chunk.section(y)))
}

fn cells(world: &SimWorld) -> Cells {
    let count = number(BlockPos::new(EDGE - 1, EDGE - 1, EDGE - 1)) + 1;
    let mut cells = Cells {
        blocks: vec![(StateId::KEEP, None); count],
        biomes: vec![BiomeId::KEEP; count],
    };
    for at in all_sections() {
        let content = world.section(at).unwrap();
        let biomes = content.biomes.as_ref().unwrap();
        for block in BlockIndex::all() {
            let place = number(at.block(block));
            cells.blocks[place].0 = content.blocks.get(block);
            cells.biomes[place] = biomes.get(block);
        }
        for entity in &content.block_entities {
            cells.blocks[number(at.block(entity.block))].1 = Some(entity.data.clone());
        }
    }
    cells
}

#[track_caller]
fn assert_world(sim: &Sim, expected: &Cells, case: &str) {
    let now = cells(&sim.world);
    if now != *expected {
        for at in all_blocks() {
            let place = number(at);
            assert_eq!(now.blocks[place], expected.blocks[place], "{case}, {at:?}");
            assert_eq!(now.biomes[place], expected.biomes[place], "{case}, {at:?}");
        }
    }
}

struct Sim {
    engine: Engine<Shared>,
    executor: Rc<SimExecutor>,
    world: SimWorld,
    disk: SimDisk,
    history: History<SimDisk>,
    tables: Tables,
    limits: KeepLimits,
    now_ms: u64,
}

fn tables(states: StateTable) -> Tables {
    let biomes = BiomeTable::new(["minecraft:plains", "minecraft:desert", "mod:marsh"]);
    Tables {
        states: Arc::new(states),
        biomes: Arc::new(biomes),
        upgrade: None,
    }
}

fn area(min: [i32; 3], max: [i32; 3]) -> BlockBox {
    let [a, b] = [min, max].map(|[x, y, z]| BlockPos::new(x, y, z));
    BlockBox::new(a, b)
}

impl Sim {
    fn new(seed: u64) -> Self {
        let clock = SimClock::default();
        let executor = Rc::new(SimExecutor::new(4, clock.clone(), seed));
        let tables = tables(states());
        let stone = tables.states.parse("stone").unwrap();
        let disk = SimDisk::default();
        let mut world = SimWorld::new(HEIGHTS, stone, clock);
        world.states = Some(Arc::clone(&tables.states));
        Self {
            engine: Engine::new(
                Shared(Rc::clone(&executor)),
                Arc::new(Memory::new(64 << 20)),
                Settings::default(),
            ),
            executor,
            world,
            history: History::open(disk.clone()).unwrap(),
            disk,
            tables,
            limits: ALL,
            now_ms: 0,
        }
    }

    fn id(&self, name: &str) -> StateId {
        self.tables.states.parse(name).unwrap()
    }

    fn submit(&mut self, operation: Operation, recorder: Box<dyn Recorder>) {
        self.submit_with(operation, None, recorder, None);
    }

    fn submit_with(
        &mut self,
        operation: Operation,
        entities: Option<Box<dyn EntityOperation>>,
        recorder: Box<dyn Recorder>,
        allowed: Option<Box<dyn Allowed>>,
    ) {
        self.engine.submit(Edit {
            session: SessionId(1),
            urgency: Urgency::Bulk,
            operation,
            entities,
            limit: None,
            generate: true,
            allowed,
            forbidden: None,
            breaker: None,
            payment: None,
            recorder: Some(recorder),
            updates: None,
        });
    }

    fn finish(&mut self) -> Summary {
        for _ in 0..10_000 {
            self.engine.slice(&mut self.world, 30_000_000);
            for _ in 0..8 {
                self.executor.run_one();
            }
            if let Some(finished) = self.engine.take_finished().pop() {
                return finished.summary;
            }
        }
        panic!("the edit does not come to an end");
    }

    fn scatter(&self, bounds: BlockBox, seed: u64) -> (Operation, Box<dyn Recorder>) {
        let operation = Scatter {
            bounds,
            seed,
            to: ["air", "sand", "dirt", "oak_log[axis=x]"]
                .map(|name| self.id(name))
                .to_vec(),
            chest: self.id("chest"),
        };
        let info = EditInfo {
            time_ms: self.now_ms,
            ..info(seed.into(), bounds)
        };
        let recorder = self
            .history
            .recorder(info, self.tables.clone(), self.limits);
        (Operation::Block(Box::new(operation)), Box::new(recorder))
    }

    fn edit(&mut self, bounds: BlockBox, seed: u64) -> Summary {
        self.now_ms += 1000;
        let (operation, recorder) = self.scatter(bounds, seed);
        self.submit(operation, recorder);
        self.finish()
    }

    fn replay(
        &mut self,
        direction: Direction,
        allowed: Option<Box<dyn Allowed>>,
    ) -> Result<Option<Summary>, HistoryError> {
        let replay = self.history.replay(direction, &self.tables)?;
        Ok(replay.map(|replay| {
            assert_eq!(replay.info.world, "minecraft:overworld");
            self.submit_with(replay.operation, replay.entities, replay.recorder, allowed);
            self.finish()
        }))
    }

    #[track_caller]
    fn done(&mut self, direction: Direction) -> bool {
        match self.replay(direction, None).unwrap() {
            Some(summary) => {
                assert_eq!(summary.end, End::Done);
                true
            }
            None => false,
        }
    }

    /// Goes on as after a new start of the server.
    fn restart(&mut self, power_failed: bool) {
        self.disk = self.disk.restarted(power_failed);
        self.history = History::open(self.disk.clone()).unwrap();
    }

    fn put(&mut self, at: BlockPos, (state, data): Cell) {
        self.world.set_state(at, state);
        if let Some(data) = data {
            let block = at.index();
            self.world.set_block_entity(at, BlockEntity { block, data });
        }
    }
}

/// An edit as the slow and obvious way keeps it: each position with what was there and what
/// came there.
struct Known {
    blocks: Vec<(usize, [Cell; 2])>,
    biomes: Vec<(usize, [BiomeId; 2])>,
}

fn differences<T: Clone + PartialEq>(old: &[T], new: &[T]) -> Vec<(usize, [T; 2])> {
    let changed = old.iter().zip(new).enumerate().filter(|(_, (a, b))| a != b);
    changed
        .map(|(at, (old, new))| (at, [old.clone(), new.clone()]))
        .collect()
}

/// Puts side `to` into the world and keeps what it replaces as the other side.
fn swap<T: Clone>(world: &mut [T], known: &mut [(usize, [T; 2])], to: usize) {
    for (at, sides) in known {
        sides[1 - to] = world[*at].clone();
        world[*at] = sides[to].clone();
    }
}

#[test]
fn undo_and_redo_equal_the_obvious_way_whatever_others_do_meanwhile() {
    for seed in 0..12 {
        let mut rng = Rng::new(seed);
        let mut sim = Sim::new(seed);
        let mut expected = cells(&sim.world);
        let mut edits: Vec<Known> = Vec::new();
        let mut done = 0;
        for step in 0..24 {
            let case = format!("seed {seed}, step {step}");
            match rng.below(8) {
                0..3 => {
                    let mut corner =
                        |max| [max, 31, max].map(|end| i32::try_from(rng.below(end + 1)).unwrap());
                    let bounds = area(corner(31), corner(31));
                    let summary = sim.edit(bounds, seed * 100 + step);
                    assert_eq!(summary.end, End::Done);
                    let now = cells(&sim.world);
                    let known = Known {
                        blocks: differences(&expected.blocks, &now.blocks),
                        biomes: differences(&expected.biomes, &now.biomes),
                    };
                    if !known.blocks.is_empty() || !known.biomes.is_empty() {
                        edits.truncate(done);
                        edits.push(known);
                        done += 1;
                    }
                    expected = now;
                }
                3..5 => {
                    assert_eq!(sim.done(Undo), done > 0, "{case}");
                    if done > 0 {
                        done -= 1;
                        swap(&mut expected.blocks, &mut edits[done].blocks, 0);
                        swap(&mut expected.biomes, &mut edits[done].biomes, 0);
                    }
                }
                5 => {
                    assert_eq!(sim.done(Redo), done < edits.len(), "{case}");
                    if done < edits.len() {
                        swap(&mut expected.blocks, &mut edits[done].blocks, 1);
                        swap(&mut expected.biomes, &mut edits[done].biomes, 1);
                        done += 1;
                    }
                }
                6 => sim.restart(false),
                _ => {
                    // Somebody builds, takes chests away and fills others.
                    for _ in 0..300 {
                        let [x, y, z] = [0; 3].map(|_| i32::try_from(rng.below(32)).unwrap());
                        let cell = match rng.below(3) {
                            0 => (sim.id("chest"), Some(data(100 + rng.below(9)))),
                            1 => (sim.id("air"), None),
                            _ => (sim.id("red_wool"), None),
                        };
                        let at = BlockPos::new(x, y, z);
                        sim.put(at, cell.clone());
                        expected.blocks[number(at)] = cell;
                    }
                }
            }
            assert_world(&sim, &expected, &case);
        }
    }
}

/// Several edits over each other, some taken back and repeated. Ends at the first failure.
fn script(sim: &mut Sim) {
    let areas = [
        area([3, 3, 3], [28, 20, 12]),
        area([0, 10, 8], [20, 31, 31]),
        area([10, 0, 0], [31, 31, 20]),
    ];
    let edit = |sim: &mut Sim, at: usize| sim.edit(areas[at % 3], at as u64).end == End::Done;
    let replay = |sim: &mut Sim, direction| matches!(sim.replay(direction, None), Ok(Some(summary)) if summary.end == End::Done);
    let _ = edit(sim, 0)
        && edit(sim, 1)
        && replay(sim, Undo)
        && replay(sim, Redo)
        && edit(sim, 2)
        && replay(sim, Undo)
        && replay(sim, Undo)
        && edit(sim, 5)
        && replay(sim, Undo);
}

/// Tries every fourth moment, so that four tests share the work.
fn crash_everywhere(part: usize) {
    let mut whole = Sim::new(1);
    let start = cells(&whole.world);
    script(&mut whole);
    let steps = whole.disk.steps();
    assert!(steps > 40, "{steps}");
    for step in (0..steps).skip(part).step_by(4) {
        for power_failed in [false, true] {
            let case = format!("step {step}, power failed: {power_failed}");
            let mut sim = Sim::new(1);
            sim.disk.stop_after(step, step);
            script(&mut sim);
            sim.restart(power_failed);
            while sim.done(Undo) {}
            assert_world(&sim, &start, &case);
            sim.history.clear().unwrap();
            assert_eq!(sim.disk.names().unwrap(), [""; 0], "{case}");
        }
    }
}

#[test]
fn after_a_crash_at_any_moment_everything_can_be_taken_back_1() {
    crash_everywhere(0);
}

#[test]
fn after_a_crash_at_any_moment_everything_can_be_taken_back_2() {
    crash_everywhere(1);
}

#[test]
fn after_a_crash_at_any_moment_everything_can_be_taken_back_3() {
    crash_everywhere(2);
}

#[test]
fn after_a_crash_at_any_moment_everything_can_be_taken_back_4() {
    crash_everywhere(3);
}

#[test]
fn a_full_disk_ends_the_edit_and_what_is_done_can_be_taken_back() {
    let mut whole = Sim::new(2);
    let start = cells(&whole.world);
    script(&mut whole);
    for room in (0..90_000).step_by(1_300) {
        let mut sim = Sim::new(2);
        sim.disk.set_room(room);
        script(&mut sim);
        while sim.done(Undo) {}
        assert_world(&sim, &start, &format!("room {room}"));
    }
    let mut sim = Sim::new(2);
    sim.disk.set_room(20_000);
    let summary = sim.edit(area([0, 0, 0], [31, 31, 31]), 1);
    let full = Failure::Record(RecordError::DiskFull);
    assert_eq!((summary.end, summary.changed), (End::Failed(full), 0));
}

#[test]
fn a_damaged_file_is_refused_as_a_whole_and_the_edit_before_it_is_next() {
    let mut sim = Sim::new(3);
    let start = cells(&sim.world);
    sim.edit(area([0, 0, 0], [9, 9, 9]), 1);
    let first = cells(&sim.world);
    sim.edit(area([5, 5, 5], [20, 9, 9]), 2);
    let second = cells(&sim.world);
    let file = "000002.seh";
    let content = sim.disk.content(file).unwrap();
    let mut rng = Rng::new(3);
    let length = u32::try_from(content.len()).unwrap();
    for case in 0..400 {
        let mut damaged = content.clone();
        let at = rng.below(length) as usize;
        match case % 3 {
            0 => damaged.truncate(at),
            1 => damaged[at] ^= 1 << rng.below(8),
            _ => damaged[at..].fill(0),
        }
        if damaged == content {
            continue;
        }
        let world = sim.world.clone();
        let disk = sim.disk.restarted(false);
        disk.set_content(file, damaged);
        let mut other = Sim::new(case);
        (other.world, other.disk) = (world, disk);
        other.restart(false);
        let result = other.replay(Undo, None);
        assert!(
            matches!(
                result,
                Err(HistoryError::Damaged | HistoryError::OtherFormat)
            ),
            "case {case}"
        );
        assert_world(&other, &second, "nothing is changed");
    }

    sim.disk
        .set_content(file, content[..content.len() / 2].to_vec());
    assert!(sim.replay(Undo, None).is_err());
    sim.restart(false);
    assert!(sim.done(Undo) && !sim.done(Undo));
    let mut expected = second;
    for at in all_blocks().map(number) {
        if first.blocks[at] != start.blocks[at] {
            expected.blocks[at] = start.blocks[at].clone();
        }
    }
    assert_world(&sim, &expected, "the edit before it is taken back");
}

#[test]
fn a_file_cut_anywhere_is_read_up_to_its_last_whole_record() {
    let mut sim = Sim::new(4);
    let start = cells(&sim.world);
    sim.edit(area([0, 0, 0], [31, 2, 31]), 1);
    let content = sim.disk.content("000001.seh").unwrap();
    let mut entries = 0;
    for length in 0..content.len() {
        // Without the index, as after a crash during the edit.
        let disk = SimDisk::default();
        disk.set_content("000001.seh", content[..length].to_vec());
        let history = History::open(disk.clone()).unwrap();
        let entry = history.next(Undo);
        entries += usize::from(entry.is_some());
        if let Some(entry) = entry {
            assert!(entry.bytes <= length as u64 && !entry.is_complete);
            assert!(history.replay(Undo, &sim.tables).unwrap().is_some());
        } else {
            assert_eq!(disk.names().unwrap(), [""; 0], "length {length}");
        }
    }
    assert!(entries > content.len() / 2);
    // The whole file is enough.
    let disk = SimDisk::default();
    disk.set_content("000001.seh", content);
    sim.disk = disk;
    sim.restart(false);
    assert!(sim.done(Undo));
    assert_world(&sim, &start, "without an index");
}

/// Everything but the blocks of a box.
#[derive(Debug)]
struct Outside(BlockBox);

impl Allowed for Outside {
    fn retain(&self, at: SectionPos, set: &mut BlockSet) {
        set.subtract(&BlockSet::from_box(at, &self.0));
    }
}

#[test]
fn protected_positions_are_left_out_counted_and_not_forgotten() {
    let mut sim = Sim::new(5);
    let start = cells(&sim.world);
    sim.edit(area([0, 0, 0], [31, 31, 31]), 2);
    let edited = cells(&sim.world);
    let protected = area([10, 4, 10], [20, 20, 20]);
    let allowed = || Some(Box::new(Outside(protected)) as Box<dyn Allowed>);

    let summary = sim.replay(Undo, allowed()).unwrap().unwrap();
    let mut expected = start.clone();
    let mut count = 0;
    for at in all_blocks()
        .filter(|&at| protected.contains(at))
        .map(number)
    {
        let (block, biome) = (&edited.blocks[at], edited.biomes[at]);
        count += u64::from(*block != start.blocks[at] || biome != start.biomes[at]);
        expected.blocks[at] = block.clone();
        expected.biomes[at] = biome;
    }
    assert_eq!((summary.end, summary.left_out), (End::Done, count));
    assert_world(&sim, &expected, "undo");
    assert_eq!(sim.history.next(Undo), None);

    // Repeating it has nothing to do there, and later all of it can be taken back.
    let summary = sim.replay(Redo, allowed()).unwrap().unwrap();
    assert_eq!(summary.left_out, 0);
    assert_world(&sim, &edited, "redo");
    assert!(sim.done(Undo));
    assert_world(&sim, &start, "undo without protection");
}

#[test]
fn chunks_that_are_gone_stay_as_they_are_until_they_are_back() {
    let mut sim = Sim::new(7);
    let start = cells(&sim.world);
    sim.edit(area([0, 0, 0], [31, 31, 31]), 3);
    let edited = cells(&sim.world);
    let is_gone = |at: BlockPos| at.section().chunk() == ChunkPos::new(1, 0);
    let mixed = |inside: &Cells, outside: &Cells| {
        let mut all = outside.clone();
        for at in all_blocks().filter(|&at| is_gone(at)).map(number) {
            all.blocks[at] = inside.blocks[at].clone();
            all.biomes[at] = inside.biomes[at];
        }
        all
    };
    for (direction, expected) in [(Undo, mixed(&edited, &start)), (Redo, edited.clone())] {
        // One that the edit has not changed does not count.
        let gone = [(1, 0), (9, 9)].map(|(x, z)| ChunkPos::new(x, z)).into();
        let replay = sim.history.replay_without(direction, &sim.tables, gone);
        let replay = replay.unwrap().unwrap();
        assert_eq!(replay.gone, 1);
        sim.submit_with(replay.operation, replay.entities, replay.recorder, None);
        assert_eq!(sim.finish().left_out, 0);
        assert_world(&sim, &expected, "without a chunk");
    }
    assert!(sim.done(Undo));
    assert_world(&sim, &start, "with all chunks again");
}

#[test]
fn a_cancelled_undo_goes_on_with_the_next_one() {
    for direction in [Undo, Redo] {
        let mut sim = Sim::new(6);
        // Slow enough that a tick does not do it all.
        sim.world.write_ns = 2_000;
        let start = cells(&sim.world);
        sim.edit(area([0, 0, 0], [31, 31, 31]), 1);
        let edited = cells(&sim.world);
        if direction == Redo {
            assert!(sim.done(Undo));
        }
        let before = cells(&sim.world);
        let replay = sim.history.replay(direction, &sim.tables);
        let replay = replay.unwrap().unwrap();
        sim.submit(replay.operation, replay.recorder);
        while cells(&sim.world) == before {
            sim.engine.slice(&mut sim.world, 30_000_000);
            sim.executor.run_all();
        }
        sim.engine.cancel(SessionId(1));
        assert_eq!(sim.finish().end, End::Cancelled);
        let half = cells(&sim.world);
        assert!(half != start && half != edited);
        // An undo goes on; what a redo has done so far is taken back.
        sim.restart(false);
        assert!(sim.done(Undo) && !sim.done(Undo));
        assert_world(&sim, &start, "undo");
        assert!(sim.done(Redo));
        assert_world(&sim, &edited, "redo");
        assert!(sim.done(Undo));
        assert_world(&sim, &start, "undo again");
    }
}

#[test]
fn a_chosen_edit_is_taken_back_wherever_it_stands() {
    let mut sim = Sim::new(5);
    let start = cells(&sim.world);
    let [one, two] = [area([0, 0, 0], [9, 9, 9]), area([20, 0, 0], [29, 9, 9])];
    sim.edit(one, 1);
    let first = cells(&sim.world);
    sim.edit(two, 2);
    let both = cells(&sim.world);
    let replay = |sim: &mut Sim, id: u128, direction| {
        let entry = sim.history.find(id).unwrap()?;
        let (history, tables) = (sim.history.clone(), sim.tables.clone());
        let replay = history.replay_one(entry.number, direction, &tables, HashSet::new());
        let replay = replay.unwrap()?;
        assert_eq!(replay.info.id, id);
        sim.submit_with(replay.operation, replay.entities, replay.recorder, None);
        assert_eq!(sim.finish().end, End::Done);
        Some(())
    };
    assert_eq!(replay(&mut sim, 3, Undo), None);
    assert_eq!(replay(&mut sim, 1, Redo), None);
    replay(&mut sim, 1, Undo).unwrap();
    assert_eq!(replay(&mut sim, 1, Undo), None);
    replay(&mut sim, 2, Undo).unwrap();
    assert_world(&sim, &start, "both undone");
    replay(&mut sim, 1, Redo).unwrap();
    assert_world(&sim, &first, "the first repeated");
    replay(&mut sim, 2, Redo).unwrap();
    assert_world(&sim, &both, "both repeated");
    // The usual undo still takes the last one.
    assert!(sim.done(Undo));
    assert_world(&sim, &first, "the second undone");
}

#[test]
fn a_cancelled_edit_leaves_alone_what_it_never_wrote() {
    let mut sim = Sim::new(7);
    sim.world.write_ns = 2_000;
    let start = cells(&sim.world);
    let (operation, recorder) = sim.scatter(area([0, 0, 0], [31, 31, 31]), 1);
    sim.submit(operation, recorder);
    while cells(&sim.world) == start {
        sim.engine.slice(&mut sim.world, 30_000_000);
        sim.executor.run_all();
    }
    sim.engine.cancel(SessionId(1));
    assert_eq!(sim.finish().end, End::Cancelled);
    let half = cells(&sim.world);
    let is_same = |at: &SectionPos| {
        BlockIndex::all()
            .map(|block| number(at.block(block)))
            .all(|place| half.blocks[place] == start.blocks[place])
    };
    let untouched = all_sections().find(is_same).unwrap();
    let mut expected = start;
    let cell = (sim.id("red_wool"), None);
    for block in BlockIndex::all() {
        sim.put(untouched.block(block), cell.clone());
        expected.blocks[number(untouched.block(block))] = cell.clone();
    }
    assert!(sim.done(Undo));
    assert_world(&sim, &expected, "built where the edit did not come to");
}

#[test]
fn old_and_large_history_makes_room_and_a_new_edit_ends_redo() {
    let bounds = area([0, 0, 0], [31, 9, 31]);
    let mut sim = Sim::new(8);
    // Odd ones have no biomes, and from the second on all have about the same size.
    sim.edit(bounds, 1);
    sim.edit(bounds, 3);
    let size = sim.history.entries()[1].bytes;
    sim.limits.bytes = size * 7 / 2;
    for seed in [5, 7, 9, 11] {
        sim.edit(bounds, seed);
    }
    let numbers = |sim: &Sim| -> Vec<_> {
        let entries = sim.history.entries();
        entries.iter().map(|entry| entry.number).collect()
    };
    assert_eq!(numbers(&sim), [4, 5, 6]);

    sim.limits.age_ms = 1_500;
    sim.edit(bounds, 13);
    assert_eq!(numbers(&sim), [6, 7]);
    sim.restart(false);
    assert_eq!(numbers(&sim), [6, 7]);

    sim.limits.age_ms = u64::MAX;
    assert!(sim.done(Undo));
    // An edit that changes nothing is none.
    let air = area([0, 40, 0], [5, 45, 5]);
    assert_eq!(sim.edit(air, 8).changed, 0);
    assert!(sim.history.next(Redo).is_some());
    sim.edit(bounds, 15);
    assert!(sim.history.next(Redo).is_none());
    assert_eq!(numbers(&sim), [6, 8]);
    assert_eq!(
        sim.disk.names().unwrap(),
        ["000006.seh", "000008.seh", "index", "spare"]
    );

    let before = cells(&sim.world);
    sim.limits.bytes = size / 2;
    let summary = sim.edit(bounds, 10);
    let too_large = Failure::Record(RecordError::TooLarge);
    assert_eq!(summary.end, End::Failed(too_large));
    if summary.changed > 0 {
        assert!(sim.done(Undo));
    }
    assert_world(&sim, &before, "too large");

    sim.limits.bytes = u64::MAX;
    sim.limits.edits = 2;
    for seed in [17, 19, 21] {
        sim.edit(bounds, seed);
    }
    assert_eq!(sim.history.entries().len(), 2);
    assert!(sim.done(Undo) && sim.done(Undo) && !sim.done(Undo));

    sim.history.clear().unwrap();
    assert!(!sim.done(Undo) && !sim.done(Redo));
    sim.restart(false);
    assert_eq!(numbers(&sim), [0; 0]);
}

/// A table with these blocks, in this order.
fn table(names: &[&str]) -> StateTable {
    let mut builder = StateTableBuilder::new(DataVersion(2));
    for (id, name) in (0..).zip(names) {
        let id = StateId::new(id).unwrap();
        let facts = &[Fact::Solid];
        let states = block_states(name, facts, &[]);
        builder.add_block(name, id, id, states).unwrap();
    }
    builder.finish().unwrap()
}

#[test]
fn files_hold_names_so_other_numbers_after_an_update_do_not_matter() {
    let old = ["minecraft:air", "minecraft:stone", "minecraft:sand"];
    let new = [
        "minecraft:air",
        "mod:new",
        "minecraft:sand",
        "minecraft:stone",
    ];
    let bounds = area([0, 0, 0], [15, 3, 15]);
    let mut sim = Sim::new(9);
    sim.tables = tables(table(&old));
    sim.world = SimWorld::new(HEIGHTS, sim.id("stone"), SimClock::default());
    let operation = |sim: &Sim| {
        Operation::Block(Box::new(Scatter {
            bounds,
            seed: 1,
            to: vec![sim.id("sand")],
            chest: sim.id("sand"),
        }))
    };
    let recorder = sim
        .history
        .recorder(info(1, bounds), sim.tables.clone(), ALL);
    let fill = operation(&sim);
    sim.submit(fill, Box::new(recorder));
    sim.finish();
    let before = cells(&sim.world);

    let renumbered = tables(table(&new));
    let translate = |cells: &Cells, from: &Tables, to: &Tables| {
        let mut cells = cells.clone();
        for (state, _) in &mut cells.blocks {
            *state = to
                .states
                .parse(&from.states.text(*state).to_string())
                .unwrap();
        }
        cells
    };
    let mut after = Sim::new(9);
    after.disk = sim.disk.restarted(false);
    after.history = History::open(after.disk.clone()).unwrap();
    after.world = SimWorld::new(
        HEIGHTS,
        renumbered.states.parse("stone").unwrap(),
        SimClock::default(),
    );
    let expected = translate(&before, &sim.tables, &renumbered);
    after.tables = renumbered;
    for at in all_blocks() {
        after.put(at, expected.blocks[number(at)].clone());
    }
    // A new block of the update is in the way, and the file learns its name.
    let place = BlockPos::new(3, 1, 3);
    let edited = (0..16)
        .flat_map(|x| (0..16).map(move |z| BlockPos::new(x, 1, z)))
        .find(|at| expected.blocks[number(*at)].0 == after.id("sand"))
        .unwrap_or(place);
    let cell = (after.id("mod:new"), None);
    after.put(edited, cell.clone());
    assert!(after.done(Undo));
    let stone = after.id("stone");
    let world = cells(&after.world);
    assert!(world.blocks.iter().all(|(state, _)| *state == stone));
    after.restart(false);
    assert!(after.done(Redo));
    let mut expected = expected.blocks;
    expected[number(edited)] = cell;
    assert_eq!(cells(&after.world).blocks, expected);

    let removed = tables(table(&["minecraft:air", "minecraft:stone"]));
    let result = after.history.replay(Undo, &removed);
    assert!(matches!(result, Err(HistoryError::UnknownName(name)) if name == "minecraft:sand"));
    assert!(after.history.next(Undo).is_some());
}

#[test]
fn what_an_older_version_of_the_game_has_written_is_upgraded_once() {
    let mut sim = Sim::new(13);
    sim.tables = tables(states_of(DataVersion(3000)));
    let bounds = area([1, 1, 1], [1, 1, 1]);
    let (at, chest) = (bounds.min(), sim.id("chest"));
    sim.put(at, (chest, Some(data(7))));
    let recorder = sim
        .history
        .recorder(info(1, bounds), sim.tables.clone(), ALL);
    let fill = Operation::Block(Box::new(crate::op::Fill {
        shape: Arc::new(bounds),
        mask: None,
        pattern: Box::new(Single(sim.id("stone"))),
        shared: Arc::default(),
    }));
    sim.submit(fill, Box::new(recorder));
    sim.finish();
    assert_eq!(
        cells(&sim.world).blocks[number(at)],
        (sim.id("stone"), None)
    );

    sim.restart(false);
    sim.tables = Tables {
        upgrade: Some(Arc::new(Renaming::new(0))),
        ..tables(states())
    };
    let now = |sim: &Sim| {
        let (_, data) = cells(&sim.world).blocks.swap_remove(number(at));
        data.map(|data| data.decode(Limits::of_bytes(1 << 16)).unwrap())
    };
    assert!(sim.done(Undo));
    assert_eq!(now(&sim).unwrap().get("From"), Some(&Tag::Int(3000)));
    // What comes into the file now is of the new version already.
    sim.put(at, (chest, Some(data(8))));
    assert!(sim.done(Redo) && now(&sim).is_none() && sim.done(Undo));
    assert_eq!(EncodedCompound::new(&now(&sim).unwrap()).unwrap(), data(8));
    sim.restart(false);
    assert!(sim.done(Redo) && sim.done(Undo));
    assert_eq!(EncodedCompound::new(&now(&sim).unwrap()).unwrap(), data(8));
}

#[test]
fn a_real_folder_keeps_the_history() {
    let path = std::env::temp_dir().join(format!("history-{}", std::process::id()));
    let sim = Sim::new(11);
    let history = History::open(Folder::new(&path)).unwrap();
    assert!(!path.exists());
    let bounds = area([0, 0, 0], [0, 0, 0]);
    let one = Entity {
        uuid: 1,
        pos: [1.5, 64.0, -7.25],
        data: data(5),
    };
    for number in 0..2 {
        let mut recorder = history.recorder(info(number, bounds), sim.tables.clone(), ALL);
        recorder
            .record_entities(EntityChange::Added, std::slice::from_ref(&one))
            .unwrap();
        recorder.finish(&ONE_ENTITY, &[]).unwrap();
    }
    let again = History::open(Folder::new(&path)).unwrap();
    assert_eq!(again.entries(), history.entries());
    assert_eq!(again.info(2).unwrap().command, "//scatter");
    let undo = again.replay(Undo, &sim.tables).unwrap().unwrap();
    assert_eq!(undo.info.id, 1);
    drop(undo);
    again.clear().unwrap();
    assert_eq!(Folder::new(&path).names().unwrap(), [""; 0]);
    std::fs::remove_dir(&path).unwrap();
}

/// Moves a box and leaves `left` behind.
fn relocate(sim: &Sim, from: BlockBox, by: [i32; 3], left: &str) -> Operation {
    relocate_all(sim, from, by, left, None).0
}

/// The same with entities, so many at most.
fn relocate_all(
    sim: &Sim,
    from: BlockBox,
    by: [i32; 3],
    left: &str,
    entities: Option<u64>,
) -> (Operation, Option<Box<dyn EntityOperation>>) {
    let clipboard = Arc::new(Clipboard::new(from, from.min()));
    let to = BlockBox::new(from.min().offset(by), from.max().offset(by));
    let copies = Copies::new(
        Arc::clone(&clipboard),
        (by, 1),
        to,
        (StateSet::new(), false),
        (&sim.tables.states, Arc::default(), 1),
    );
    let copy = Copy {
        clipboard,
        shape: Arc::new(from),
        mask: None,
        air: sim.id("air"),
        cut: Some(Box::new(Single(sim.id(left)))),
        copies: Some(copies),
        biomes: false,
        entities,
        room: Room::of(Arc::new(Memory::new(64 << 20))),
        max_block_entities: u64::MAX,
        shared: Arc::default(),
    };
    copy.into_operation()
}

#[test]
fn an_overlapping_move_of_full_chests_is_taken_back_and_repeated() {
    // Leaving chests behind replaces some of them by empty ones of the same state.
    for (seed, left) in (1..).zip(["air", "chest"]) {
        let mut sim = Sim::new(seed);
        sim.edit(area([0; 3], [31; 3]), seed);
        let before = cells(&sim.world);
        let from = area([3, 2, 4], [24, 25, 20]);
        let by = [7, 5, 9];
        let recorder = sim
            .history
            .recorder(info(99, from), sim.tables.clone(), ALL);
        let operation = relocate(&sim, from, by, left);
        sim.submit(operation, Box::new(recorder));
        assert_eq!(sim.finish().end, End::Done);
        let after = cells(&sim.world);
        for at in all_blocks() {
            let source = at.offset(by.map(|by| -by));
            if from.contains(source) {
                assert_eq!(after.blocks[number(at)], before.blocks[number(source)]);
            } else if from.contains(at) {
                let (state, data) = &after.blocks[number(at)];
                assert_eq!(*state, sim.id(left));
                let fresh = |data| data == &EncodedCompound::new(&Compound::new()).unwrap();
                assert!(data.as_ref().is_none_or(fresh), "{at:?}");
            } else {
                assert_eq!(after.blocks[number(at)], before.blocks[number(at)]);
            }
        }
        for _ in 0..2 {
            assert!(sim.done(Undo));
            assert_world(&sim, &before, "undo");
            assert!(sim.done(Redo));
            assert_world(&sim, &after, "redo");
        }
    }
}

#[test]
fn a_move_far_away_and_its_undo_need_no_chunk_in_between() {
    let mut sim = Sim::new(3);
    let from = area([0, 0, 0], [40, 5, 5]);
    for x in 5..60 {
        for z in 5..60 {
            sim.world.set_broken(ChunkPos::new(x, z));
        }
    }
    let recorder = sim
        .history
        .recorder(info(99, from), sim.tables.clone(), ALL);
    let operation = relocate(&sim, from, [1000, 0, 1000], "sand");
    sim.submit(operation, Box::new(recorder));
    let moved = sim.finish();
    assert_eq!((moved.end, moved.not_loaded), (End::Done, 0));
    assert_eq!(moved.changed, from.volume());
    let undone = sim.replay(Undo, None).unwrap().unwrap();
    assert_eq!((undone.end, undone.not_loaded), (End::Done, 0));
    assert_eq!(undone.changed, from.volume());
}

#[test]
fn a_move_leaves_protected_positions_alone_on_both_sides() {
    let mut sim = Sim::new(4);
    sim.edit(area([0; 3], [31; 3]), 4);
    let before = cells(&sim.world);
    let (from, by) = (area([2, 2, 2], [9, 9, 9]), [15, 0, 0]);
    let protected = area([8, 0, 0], [18, 31, 31]);
    let recorder = sim
        .history
        .recorder(info(99, from), sim.tables.clone(), ALL);
    let operation = relocate(&sim, from, by, "sand");
    let allowed = Some(Box::new(Outside(protected)) as Box<dyn Allowed>);
    sim.submit_with(operation, None, Box::new(recorder), allowed);
    let summary = sim.finish();
    assert!(summary.end == End::Done && summary.left_out > 0);
    let after = cells(&sim.world);
    for at in all_blocks() {
        let source = at.offset(by.map(|by: i32| -by));
        let expected = if !protected.contains(at) && from.contains(source) {
            before.blocks[number(source)].clone()
        } else if !protected.contains(at) && from.contains(at) {
            (sim.id("sand"), None)
        } else {
            before.blocks[number(at)].clone()
        };
        assert_eq!(after.blocks[number(at)], expected, "{at:?}");
    }
    assert!(sim.done(Undo));
    assert_world(&sim, &before, "undo");
}
