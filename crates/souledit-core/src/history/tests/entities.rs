//! Entities that an edit removes and adds, and their way back.

use super::*;
use crate::op::{EntityOperation, Within};
use crate::world::WorldAccess;

const BOUNDS: [[i32; 3]; 2] = [[0, 0, 0], [63, 20, 63]];
/// Entities in the world before the edit.
const OLD: std::ops::Range<u128> = 1..81;

/// Removes those with even ids among the entities in a box and adds others.
#[derive(Debug)]
struct Exchange {
    within: Within,
    found: Vec<Entity>,
    added: Vec<Entity>,
}

impl EntityOperation for Exchange {
    fn within(&self) -> Within {
        self.within
    }

    fn found(&mut self, entities: Vec<Entity>) {
        assert_eq!(self.found, []);
        self.found = entities;
    }

    fn removed(&mut self) -> Result<Vec<Entity>, RecordError> {
        self.found.retain(|entity| entity.uuid.is_multiple_of(2));
        Ok(std::mem::take(&mut self.found))
    }

    fn added(&mut self) -> Result<Vec<Entity>, RecordError> {
        Ok(std::mem::take(&mut self.added))
    }
}

/// An entity whose place follows from its id.
fn entity(uuid: u128) -> Entity {
    let mut rng = Rng::new(u64::try_from(uuid).unwrap());
    let mut coordinate = |size: u32| f64::from(rng.below(size * 4)) / 4.0;
    Entity {
        uuid,
        pos: [coordinate(64), coordinate(21), coordinate(64)],
        data: data(rng.below(1000)),
    }
}

fn exchange(added: std::ops::Range<u128>) -> Exchange {
    let [min, max] = BOUNDS;
    Exchange {
        within: Within::Blocks(area(min, max)),
        found: Vec::new(),
        added: added.map(entity).collect(),
    }
}

fn entities(sim: &mut Sim) -> Vec<Entity> {
    let mut all = sim.world.all_entities().clone();
    all.sort_by_key(|entity| entity.uuid);
    all
}

impl Sim {
    fn with_entities(seed: u64) -> Self {
        let mut sim = Self::new(seed);
        sim.world.all_entities().extend(OLD.map(entity));
        sim
    }

    /// An edit of the entities and of some blocks.
    fn exchange(&mut self, blocks: BlockBox, seed: u64) {
        let (operation, recorder) = self.scatter(blocks, seed);
        let entities = Box::new(exchange(101..171));
        self.submit_with(operation, Some(entities), recorder, None);
    }

    fn change(&mut self, uuid: u128, change: impl FnOnce(&mut Entity)) {
        let mut all = self.world.all_entities().iter_mut();
        change(all.find(|entity| entity.uuid == uuid).unwrap());
    }

    fn kill(&mut self, uuid: u128) {
        self.world.all_entities().retain(|e| e.uuid != uuid);
    }
}

#[test]
fn entities_go_before_the_blocks_and_come_after_them() {
    let mut sim = Sim::with_entities(1);
    sim.world.write_ns = 2_000;
    let start = cells(&sim.world);
    let [min, max] = BOUNDS;
    for chunk in area(min, max).chunks() {
        sim.world.set_loaded(chunk, chunk.x == 1);
    }
    sim.exchange(area(min, max), 2);
    let mut after_blocks = None;
    let summary = loop {
        sim.engine.slice(&mut sim.world, 30_000_000);
        sim.executor.run_one();
        let ids: Vec<_> = entities(&mut sim).iter().map(|e| e.uuid).collect();
        if ids.iter().any(|&id| id < 100 && id % 2 == 0) {
            assert!(cells(&sim.world) == start, "a block came first");
        }
        if ids.iter().any(|&id| id > 100) && after_blocks.is_none() {
            after_blocks = Some(cells(&sim.world));
        }
        if let Some(finished) = sim.engine.take_finished().pop() {
            break finished.summary;
        }
    };
    assert_eq!((summary.end, summary.entities), (End::Done, 40 + 70));
    assert!(after_blocks.unwrap() == cells(&sim.world));
}

#[test]
fn undo_and_redo_bring_entities_back_as_they_were_last() {
    let mut sim = Sim::with_entities(2);
    let start = entities(&mut sim);
    sim.exchange(area([0, 0, 0], [20, 3, 20]), 3);
    assert_eq!(sim.finish().end, End::Done);
    let odd = OLD.filter(|id| id % 2 == 1);
    let mut edited: Vec<_> = odd.chain(101..171).map(entity).collect();
    assert_eq!(entities(&mut sim), edited);

    // One has gone elsewhere with something in it, another one is dead.
    let moved = Entity {
        pos: [500.0, 3.0, -20.5],
        data: data(7777),
        ..entity(103)
    };
    sim.change(103, |entity| *entity = moved.clone());
    sim.kill(104);
    sim.restart(false);
    assert!(sim.done(Undo));
    assert_eq!(entities(&mut sim), start);
    sim.kill(6);
    sim.change(8, |entity| entity.data = data(8888));
    assert!(sim.done(Redo));
    edited.retain(|entity| entity.uuid != 104);
    *edited.iter_mut().find(|e| e.uuid == 103).unwrap() = moved;
    assert_eq!(entities(&mut sim), edited);

    assert!(sim.done(Undo));
    let mut expected = start;
    expected.retain(|entity| entity.uuid != 6);
    expected.iter_mut().find(|e| e.uuid == 8).unwrap().data = data(8888);
    assert_eq!(entities(&mut sim), expected);
}

#[test]
fn wherever_it_is_cancelled_no_entity_is_lost_or_doubled() {
    let table = [None, Some(Undo), Some(Redo)];
    for (cancelled, ticks) in table.into_iter().flat_map(|c| (0..30).map(move |t| (c, t))) {
        let mut sim = Sim::with_entities(3);
        let start = entities(&mut sim);
        sim.exchange(area([0, 0, 0], [3, 3, 3]), 4);
        let mut edited = Vec::new();
        if cancelled.is_some() {
            sim.finish();
            edited = entities(&mut sim);
        }
        if cancelled == Some(Redo) {
            assert!(sim.done(Undo));
        }
        if let Some(direction) = cancelled {
            let replay = sim.history.replay(direction, &sim.tables).unwrap().unwrap();
            sim.submit_with(replay.operation, replay.entities, replay.recorder, None);
        }
        for _ in 0..ticks {
            sim.engine.slice(&mut sim.world, 30_000_000);
            sim.executor.run_one();
        }
        sim.engine.cancel(SessionId(1));
        sim.finish();
        sim.done(Undo);
        assert_eq!(entities(&mut sim), start, "{cancelled:?} after {ticks}");
        if cancelled.is_some() {
            assert!(sim.done(Redo));
            assert_eq!(entities(&mut sim), edited, "{cancelled:?} after {ticks}");
        }
    }
}

#[test]
fn protected_entities_are_left_out() {
    let mut sim = Sim::with_entities(4);
    let protected = area([0, 0, 0], [30, 20, 63]);
    let is_protected = |entity: &Entity| protected.contains(entity.block());
    let [min, max] = BOUNDS;
    let recorder = sim
        .history
        .recorder(info(1, area(min, max)), sim.tables.clone(), ALL);
    let work = Box::new(exchange(101..171));
    let allowed = Box::new(Outside(protected));
    let nothing = Operation::nothing();
    sim.submit_with(nothing, Some(work), Box::new(recorder), Some(allowed));
    let summary = sim.finish();
    let to_change = OLD.filter(|id| id % 2 == 0).chain(101..171).map(entity);
    let kept = to_change.filter(is_protected).count() as u64;
    assert!(kept > 0);
    assert_eq!((summary.left_out, summary.entities), (kept, 110 - kept));
    let expected = (OLD.map(entity))
        .filter(|entity| entity.uuid % 2 == 1 || is_protected(entity))
        .chain(
            (101..171)
                .map(entity)
                .filter(|entity| !is_protected(entity)),
        );
    assert_eq!(entities(&mut sim), expected.collect::<Vec<_>>());
}

#[test]
fn an_edit_of_entities_alone_is_kept_if_it_did_something() {
    let mut sim = Sim::new(5);
    let [min, max] = BOUNDS;
    let within = Within::Loaded(area(
        [-30_000_000, 0, -30_000_000],
        [30_000_000, 31, 30_000_000],
    ));
    let unloaded = entity(2).chunk();
    for (seed, count) in [(0, 0), (1, 50)] {
        sim.world
            .all_entities()
            .extend((2..102).take(count * 2).map(entity));
        sim.world.set_loaded(unloaded, false);
        let work = Exchange {
            within,
            ..exchange(0..0)
        };
        let recorder = sim
            .history
            .recorder(info(seed, area(min, max)), sim.tables.clone(), ALL);
        let nothing = Operation::nothing();
        sim.submit_with(nothing, Some(Box::new(work)), Box::new(recorder), None);
        let summary = sim.finish();
        let is_there = |id: &u128| entity(*id).chunk() != unloaded;
        let expected = (2..102).step_by(2).take(count).filter(is_there).count();
        assert_eq!(summary.entities, expected as u64);
        assert_eq!(sim.history.entries().len(), usize::from(count > 0));
        assert!(!sim.world.is_loaded(unloaded));
    }
    assert!(sim.done(Undo));
    let expected: Vec<_> = (2..102).map(entity).collect();
    assert_eq!(entities(&mut sim), expected);
}

/// A box with entities to move, and where to.
const FROM: [[i32; 3]; 2] = [[3, 0, 3], [40, 20, 40]];
const BY: [i32; 3] = [9, 0, -2];

fn is_moved(entity: &Entity) -> bool {
    let [min, max] = FROM;
    area(min, max).contains(entity.block())
}

/// Moves the box, and changes what an entity holds as long as it stands there. Answers what it
/// held at last.
fn move_all(sim: &mut Sim, watched: u128, steps: usize) -> EncodedCompound {
    let [min, max] = FROM;
    let from = area(min, max);
    let (operation, entities) = relocate_all(sim, from, BY, "air", Some(80));
    let info = info(7, from);
    let recorder = sim.history.recorder(info, sim.tables.clone(), ALL);
    sim.submit_with(operation, entities, Box::new(recorder), None);
    let old = self::entity(watched).pos;
    let mut last = data(0);
    for number in 0.. {
        let mut all = sim.world.all_entities().iter_mut();
        if let Some(entity) =
            all.find(|e| e.uuid == watched && e.pos.map(f64::to_bits) == old.map(f64::to_bits))
        {
            last = data(5_000 + number);
            entity.data = last.clone();
        }
        if number as usize == steps {
            sim.engine.cancel(SessionId(1));
        }
        sim.engine.slice(&mut sim.world, 30_000_000);
        sim.executor.run_one();
        if sim.engine.take_finished().pop().is_some() {
            break;
        }
    }
    last
}

#[test]
fn a_moved_entity_is_the_same_with_what_it_got_meanwhile() {
    let mut sim = Sim::with_entities(5);
    let start = entities(&mut sim);
    let watched = start.iter().find(|entity| is_moved(entity)).unwrap().uuid;
    let last = move_all(&mut sim, watched, usize::MAX);
    assert_ne!(last, data(5_000), "it changed after it was copied");
    let mut before = start;
    before.iter_mut().find(|e| e.uuid == watched).unwrap().data = last;
    let mut after = before.clone();
    for entity in after.iter_mut().filter(|entity| is_moved(entity)) {
        entity.pos = std::array::from_fn(|axis| entity.pos[axis] + f64::from(BY[axis]));
    }
    assert_ne!(before, after);
    assert_eq!(entities(&mut sim), after);
    for _ in 0..2 {
        assert!(sim.done(Undo));
        assert_eq!(entities(&mut sim), before);
        assert!(sim.done(Redo));
        assert_eq!(entities(&mut sim), after);
    }
}

#[test]
fn wherever_a_move_is_cancelled_its_undo_brings_all_entities_back() {
    for steps in 0..60 {
        let mut sim = Sim::with_entities(6);
        let mut start = entities(&mut sim);
        let watched = start.iter().find(|entity| is_moved(entity)).unwrap().uuid;
        let last = move_all(&mut sim, watched, steps);
        start.iter_mut().find(|e| e.uuid == watched).unwrap().data = last;
        if sim.history.entries().is_empty() {
            assert_eq!(entities(&mut sim), start);
        } else {
            assert!(sim.done(Undo));
            assert_eq!(entities(&mut sim), start, "{steps}");
        }
    }
}
