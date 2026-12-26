//! Edits that look for what they change.

use std::collections::{HashSet, VecDeque};

use super::*;
use crate::common::shape::Shape;
use crate::common::state::Direction;
use crate::op::{BoxOperation, Detached, Flood, NewSections, Steps, Through};

const DOWN: &[Direction] = &[
    Direction::Down,
    Direction::North,
    Direction::East,
    Direction::South,
    Direction::West,
];

/// Stone with holes of air and dirt.
fn cave(sim: &mut Sim, bounds: BlockBox, seed: u64) {
    let mut rng = Rng::new(seed);
    for at in blocks(bounds) {
        match rng.below(20) {
            0..8 => sim.world.set_state(at, id("air")),
            8 => sim.world.set_state(at, id("dirt")),
            _ => {}
        }
    }
}

fn flood(start: BlockPos, within: BlockBox, steps: Steps) -> Flood {
    let air: StateSet = [id("air")].into_iter().collect();
    Flood {
        start: Arc::new(BlockBox::new(start, start)),
        within: Arc::new(within),
        through: Through::Matching(Box::new(States::new(air, &STATES))),
        steps,
        limit: u64::MAX,
        holds_others: true,
        shared: Arc::default(),
    }
}

fn then_sand(flood: Flood) -> Operation {
    flood.then(|reached| {
        let shape: Arc<dyn Shape> = Arc::new(reached.blocks?);
        Some(Operation::Block(Box::new(Fill {
            shape,
            mask: None,
            pattern: Box::new(Single(id("sand"))),
            shared: Arc::default(),
        })))
    })
}

/// What a flood through air reaches, block by block.
fn slow(world: &SimWorld, start: BlockPos, within: BlockBox, steps: Steps) -> HashSet<BlockPos> {
    let offsets: Vec<[i32; 3]> = match steps {
        Steps::Sides(sides) => sides.iter().map(|side| side.offset()).collect(),
        Steps::Around => blocks(area([-1; 3], [1; 3]))
            .map(|at| [at.x, at.y, at.z])
            .collect(),
    };
    let mut reached = HashSet::new();
    let mut next = VecDeque::from([start]);
    while let Some(at) = next.pop_front() {
        let is_open = within.contains(at) && world.state(at) == Some(id("air"));
        if is_open && reached.insert(at) {
            next.extend(offsets.iter().map(|&offset| at.offset(offset)));
        }
    }
    reached
}

#[test]
fn a_flood_reaches_what_going_block_by_block_reaches() {
    let within = area([-60, 2, -35], [70, 50, 40]);
    let start = BlockPos::new(3, 49, 5);
    let table = [
        (Steps::Sides(&Direction::ALL), 1),
        (Steps::Sides(DOWN), 8),
        (Steps::Around, 8),
    ];
    side_by_side((1..).zip(table), |(seed, (steps, workers))| {
        let mut sim = Sim::new(workers, seed);
        cave(&mut sim, within.grown(3), seed);
        sim.world.set_state(start, id("air"));
        let expected = slow(&sim.world, start, within, steps);
        assert!(expected.len() > 1000, "{}", expected.len());
        sim.submit(1, Urgency::Bulk, then_sand(flood(start, within, steps)));
        let summary = sim.finish().remove(0).summary;
        assert_eq!(
            (summary.end, summary.changed),
            (End::Done, expected.len() as u64)
        );
        let sand = Some(id("sand"));
        assert!(expected.iter().all(|&at| sim.world.state(at) == sand));
    });
}

#[test]
fn a_flood_stops_at_its_limit_at_the_same_blocks() {
    let within = area([-45, 0, -45], [45, 63, 45]);
    let start = BlockPos::new(0, 30, 0);
    let run = |workers| {
        let mut sim = Sim::new(workers, workers as u64);
        cave(&mut sim, within, 7);
        sim.world.set_state(start, id("air"));
        let mut flood = flood(start, within, Steps::Around);
        flood.limit = 50_000;
        sim.submit(1, Urgency::Bulk, then_sand(flood));
        assert_eq!(sim.finish()[0].summary.changed, 50_000);
        let sand = Some(id("sand"));
        blocks(within)
            .filter(|&at| sim.world.state(at) == sand)
            .collect::<Vec<_>>()
    };
    let same = run(1) == run(8);
    assert!(same);
}

#[test]
fn a_flood_of_the_first_kind_ends_at_chunks_that_are_missing() {
    let mut sim = Sim::new(4, 1);
    let lake = area([0, 10, 0], [79, 12, 15]);
    for at in blocks(lake) {
        let state = if at.x % 3 == 0 {
            "water[level=2]"
        } else {
            "water"
        };
        sim.world.set_state(at, id(state));
    }
    sim.world.set_broken(ChunkPos::new(3, 0));
    let everywhere = area([-30_000, 0, -30_000], [30_000, 63, 30_000]);
    let mut flood = flood(
        BlockPos::new(5, 12, 5),
        everywhere,
        Steps::Sides(&Direction::ALL),
    );
    flood.through = Through::SameKind(Arc::new(states()));
    flood.holds_others = false;
    let found = Arc::new(Mutex::new(None));
    let result = Arc::clone(&found);
    let operation = flood.then(move |reached| {
        *result.lock().unwrap() = reached.blocks.map(|blocks| blocks.bounds());
        None
    });
    sim.submit(1, Urgency::Bulk, operation);
    sim.tick(0);
    // It changes nothing, so another edit far away or near does not wait for it.
    sim.submit(
        2,
        Urgency::Interactive,
        fill(area([90, 0, 0], [99, 9, 9]), None, "dirt"),
    );
    sim.engine.slice(&mut sim.world, 30_000_000);
    sim.executor.run_all();
    let finished = sim.finish();
    assert_eq!(finished.len(), 2);
    let search = finished
        .iter()
        .find(|edit| edit.session == SessionId(1))
        .unwrap();
    assert_eq!((search.summary.changed, search.summary.not_loaded), (0, 1));
    let bounds = found.lock().unwrap().take();
    assert_eq!(bounds, Some(area([0, 10, 0], [47, 12, 15])));
}

#[test]
fn later_edits_wait_for_a_search_that_will_change_something() {
    for seed in 0..5 {
        let mut sim = Sim::new(4, seed);
        let within = area([0, 0, 0], [99, 40, 60]);
        sim.world.set_state(BlockPos::new(1, 1, 1), id("air"));
        let start = BlockPos::new(1, 1, 1);
        let steps = Steps::Sides(&Direction::ALL);
        sim.submit(1, Urgency::Bulk, then_sand(flood(start, within, steps)));
        sim.submit(2, Urgency::Bulk, fill(within, None, "air"));
        sim.finish();
        // The flood saw one hole only, and the other edit came after it.
        assert_eq!(count(&sim.world, within, id("air")) as u64, within.volume());
    }
}

#[test]
fn a_cancelled_search_gives_everything_back() {
    for ticks in 0..6 {
        let mut sim = Sim::new(4, 3);
        let within = area([-40, 0, -40], [40, 40, 40]);
        cave(&mut sim, within, 3);
        let start = BlockPos::new(0, 30, 0);
        sim.world.set_state(start, id("air"));
        sim.submit(
            1,
            Urgency::Bulk,
            then_sand(flood(start, within, Steps::Around)),
        );
        for _ in 0..ticks {
            sim.tick(1);
        }
        sim.engine.cancel(SessionId(1));
        assert_eq!(sim.finish()[0].summary.end, End::Cancelled);
    }
}

/// Every block gets the one at the opposite place of the box.
#[derive(Debug)]
struct Mirrored(BlockBox);

impl BoxOperation for Mirrored {
    fn bounds(&self) -> BlockBox {
        self.0
    }
    fn reach(&self) -> Reach {
        Reach::NONE
    }
    fn compute(&self, old: &dyn OldWorld, new: &mut NewSections) {
        let (min, max) = (self.0.min(), self.0.max());
        for at in blocks(self.0) {
            let from = BlockPos::new(
                min.x + max.x - at.x,
                min.y + max.y - at.y,
                min.z + max.z - at.z,
            );
            if let Some(state) = old.state(from) {
                new.section(at.section()).blocks.set(at.index(), state);
            }
        }
    }
}

#[test]
fn a_box_is_computed_in_one_piece() {
    let bounds = area([-9, 3, -20], [25, 40, 14]);
    for urgency in [Urgency::Interactive, Urgency::Bulk] {
        let mut sim = Sim::new(4, 2);
        cave(&mut sim, bounds.grown(2), 5);
        let before = sim.world.clone();
        sim.submit(1, urgency, Operation::whole(Mirrored(bounds)));
        assert_eq!(sim.finish()[0].summary.end, End::Done);
        let (min, max) = (bounds.min(), bounds.max());
        for at in blocks(bounds.grown(2)) {
            let from = BlockPos::new(
                min.x + max.x - at.x,
                min.y + max.y - at.y,
                min.z + max.z - at.z,
            );
            let from = if bounds.contains(at) { from } else { at };
            assert_eq!(sim.world.state(at), before.state(from), "{at:?}");
        }
    }
}

#[test]
fn only_what_nothing_holds_is_changed() {
    // A bar of dirt in a cave of air, across the borders of chunks.
    let (cave, bar) = (
        area([0, 0, 0], [40, 40, 10]),
        area([10, 20, 5], [30, 20, 5]),
    );
    for (holder, is_held) in [
        (None, false),
        (Some([31, 20, 5]), true),
        (Some([16, 19, 5]), true),
        // Only across an edge.
        (Some([31, 21, 5]), false),
    ] {
        let mut sim = Sim::new(4, 1);
        blocks(cave).for_each(|at| sim.world.set_state(at, id("air")));
        blocks(bar).for_each(|at| sim.world.set_state(at, id("dirt")));
        if let Some([x, y, z]) = holder {
            sim.world.set_state(BlockPos::new(x, y, z), id("stone"));
        }
        let told = Arc::new(Mutex::new(false));
        let (tell, dirt) = (Arc::clone(&told), [id("dirt")].into_iter().collect());
        let start = BlockPos::new(20, 20, 5);
        let flood = Flood {
            through: Through::Matching(Box::new(States::new(dirt, &STATES))),
            ..flood(start, cave, Steps::Around)
        };
        let operation = flood.then(move |reached| {
            let shape: Arc<dyn Shape> = Arc::new(reached.blocks?);
            let fill = Operation::Block(Box::new(Fill {
                shape: Arc::clone(&shape),
                mask: None,
                pattern: Box::new(Single(id("air"))),
                shared: Arc::default(),
            }));
            let holds = [id("stone")].into_iter().collect();
            Some(Detached::then(shape, holds, fill, move || {
                *tell.lock().unwrap() = true;
            }))
        });
        sim.submit(1, Urgency::Interactive, operation);
        let summary = sim.finish().remove(0).summary;
        let expected = if is_held { 0 } else { 21 };
        assert_eq!((summary.end, summary.changed), (End::Done, expected));
        assert_eq!(*told.lock().unwrap(), is_held, "{holder:?}");
    }
}

#[test]
fn the_breaker_gets_what_really_changes() {
    let mut sim = Sim::new(4, 1);
    let place = area([14, 5, 5], [17, 5, 5]);
    sim.world.set_state(BlockPos::new(15, 5, 5), id("air"));
    sim.engine.submit(Edit {
        session: SessionId(1),
        urgency: Urgency::Interactive,
        operation: fill(place, None, "air"),
        entities: None,
        limit: None,
        generate: true,
        allowed: None,
        forbidden: None,
        breaker: Some(7),
        payment: None,
        recorder: None,
        updates: None,
    });
    sim.finish();
    let mut broken = sim.world.broken_by.clone();
    broken.sort_by_key(|(at, ..)| at.x);
    let expected = [14, 16, 17].map(|x| (BlockPos::new(x, 5, 5), id("stone"), 7));
    assert_eq!(broken, expected);
}
