//! Things that reach from chunk to chunk.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use super::*;
use crate::op::{Placed, PlacementOperation};

const REACH: i32 = 19;

/// Crosses of dirt, sand or air on every block of grass, long enough to leave their chunk.
#[derive(Debug)]
struct Crosses {
    bounds: BlockBox,
    asked: Arc<AtomicUsize>,
}

fn cross(at: BlockPos) -> impl Iterator<Item = (BlockPos, StateId)> {
    let states = ["dirt", "sand", "air"].map(id);
    let state = states[(at.x * 7 + at.z).rem_euclid(3) as usize];
    (-REACH..=REACH)
        .flat_map(move |by| [[by, 0, 0], [0, by, 0], [0, 0, by]])
        .map(move |offset| (at.offset(offset), state))
}

fn starts(old: &dyn OldWorld, within: BlockBox) -> Vec<BlockPos> {
    let marks = id("grass_block");
    blocks(within)
        .filter(|&at| old.state(at) == Some(marks))
        .collect()
}

impl PlacementOperation for Crosses {
    type Things = std::vec::IntoIter<BlockPos>;

    fn bounds(&self) -> BlockBox {
        self.bounds
    }
    fn spread(&self) -> u32 {
        REACH.unsigned_abs()
    }
    fn reach(&self) -> Reach {
        Reach::NONE
    }
    fn find(&self, at: ChunkPos, old: &dyn OldWorld) -> Self::Things {
        self.asked.fetch_add(1, Relaxed);
        let column = BlockBox::new(
            at.section(HEIGHTS.min().unwrap()).bounds().min(),
            at.section(HEIGHTS.max().unwrap()).bounds().max(),
        );
        starts(old, column.intersection(&self.bounds).unwrap()).into_iter()
    }
    fn place(&self, things: &mut Self::Things, _: &dyn OldWorld, out: &mut Placed) -> bool {
        let Some(start) = things.next() else {
            return false;
        };
        for (block, state) in cross(start) {
            out.put(block, state);
        }
        true
    }
}

/// Compares with a world in which the things are put chunk by chunk.
fn check<const SMALL: bool>(workers: usize, seed: u64, bounds: BlockBox) {
    let mut sim = Simulation::<SMALL>::new(workers, seed);
    let mut rng = Rng::new(7);
    for _ in 0..90 {
        let [x, y, z] = bounds.size().map(|size| rng.below(size).cast_signed());
        let at = bounds.min().offset([x, y, z]);
        sim.world.set_state(at, id("grass_block"));
    }
    let mut expected = sim.world.clone();
    // Chunk by chunk, the southern and then the eastern one last.
    for chunk in bounds.chunks() {
        let column = BlockBox::new(
            chunk.section(0).bounds().min(),
            chunk.section(3).bounds().max(),
        );
        let within = column.intersection(&bounds).unwrap();
        for start in starts(&sim.world, within) {
            for (at, state) in cross(start).filter(|(at, _)| (0..64).contains(&at.y)) {
                expected.set_state(at, state);
            }
        }
    }
    let asked = Arc::new(AtomicUsize::new(0));
    let operation = Crosses {
        bounds,
        asked: Arc::clone(&asked),
    };
    sim.submit(1, Urgency::Bulk, Operation::placement(operation));
    assert_eq!(sim.finish()[0].summary.end, End::Done);
    assert_eq!(asked.load(Relaxed), bounds.chunks().count());
    for at in blocks(area([-70, 0, -50], [80, 63, 100])) {
        assert_eq!(sim.world.state(at), expected.state(at), "{at:?}");
    }
}

#[test]
fn things_reach_into_other_chunks_and_are_planned_once() {
    let large = area([-40, 5, -20], [50, 60, 70]);
    // So small that everything around it is read at once.
    let small = area([-9, 20, 3], [20, 41, 30]);
    for (workers, seed, bounds) in [(1, 1, large), (8, 2, large), (8, 3, large), (8, 4, small)] {
        check::<false>(workers, seed, bounds);
    }
    check::<true>(1, 5, small);
    check::<true>(8, 6, large);
}

#[test]
fn threads_plan_things_once_too() {
    let bounds = area([0, 0, 0], [160, 60, 160]);
    let clock = SimClock::default();
    let mut world = SimWorld::new(HEIGHTS, id("stone"), clock.clone());
    for at in blocks(bounds).step_by(9973) {
        world.set_state(at, id("grass_block"));
    }
    let asked = Arc::new(AtomicUsize::new(0));
    let operation = Crosses {
        bounds,
        asked: Arc::clone(&asked),
    };
    let memory = Arc::new(Memory::new(256 << 20));
    let mut engine = Engine::new(Threads(clock), memory, Settings::default());
    engine.submit(Edit {
        session: SessionId(1),
        urgency: Urgency::Bulk,
        operation: Operation::placement(operation),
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
    assert_eq!(engine.take_finished()[0].summary.end, End::Done);
    assert_eq!(asked.load(Relaxed), bounds.chunks().count());
}
