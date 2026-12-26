//! Edits in chunks that are not loaded.

use super::*;
use crate::common::shape::Region;
use crate::op::{Flood, StateCounts, Steps, Survey, Through};
use crate::world::WorldAccess as _;

/// Ticks until everything is over, while chunks that nobody looks at may go at any time.
fn finish_while_unloading(sim: &mut Sim, around: BlockBox, seed: u64) -> Summary {
    let mut rng = Rng::new(seed);
    let chunks: Vec<_> = around.chunks().collect();
    for _ in 0..10_000 {
        sim.tick(4);
        if sim.engine.is_idle() {
            sim.executor.run_all();
            assert_eq!((sim.memory.used(), sim.world.kept().0), (0, 0));
            return sim.engine.take_finished().remove(0).summary;
        }
        let some = rng.below(u32::try_from(chunks.len()).unwrap());
        let chunk = chunks[some as usize];
        sim.world.set_loaded(chunk, false);
    }
    panic!("the engine does not come to an end");
}

#[test]
fn unloaded_chunks_make_no_difference() {
    let bounds = area([-60, 5, -70], [70, 40, 60]);
    let table: [([i32; 3], Reach); 5] = [
        ([0, 0, 0], Reach::NONE),
        ([1, -1, -1], Reach::blocks(1)),
        ([-35, 7, 20], Reach::blocks(35)),
        ([5, 0, -130], Reach::blocks(130)),
        (
            [40, 0, -33],
            Reach::area(area([-20, 5, -103], [110, 40, 27])),
        ),
    ];
    for (seed, (offset, reach)) in (0..).zip(table) {
        let mut sim = Sim::new(4, seed);
        let mut rng = Rng::new(seed);
        for at in blocks(bounds.grown(8)) {
            if rng.below(3) == 0 {
                sim.world.set_state(at, id("dirt"));
            }
        }
        let operation = Spread {
            bounds,
            dirt: id("dirt"),
            offset,
            reach,
        };
        let expected: Vec<_> = blocks(bounds)
            .filter(|&at| operation.matches(&sim.world, at))
            .collect();
        let around = bounds.grown(140);
        for chunk in around.chunks() {
            sim.world.set_loaded(chunk, false);
        }
        sim.submit(1, Urgency::Bulk, Operation::Block(Box::new(operation)));
        let summary = finish_while_unloading(&mut sim, around, seed);
        assert_eq!((summary.end, summary.not_loaded), (End::Done, 0));
        assert_eq!(summary.changed, expected.len() as u64);
        let sand = id("sand");
        assert!(expected.iter().all(|&at| sim.world.state(at) == Some(sand)));
        assert_eq!(count(&sim.world, bounds, sand), expected.len());
    }
}

#[test]
fn chunks_that_go_before_they_are_written_come_back_together() {
    let mut sim = Sim::new(4, 1);
    let bounds = area([0, 0, 0], [159, 15, 159]);
    sim.submit(1, Urgency::Bulk, fill(bounds, None, "dirt"));
    // The world keeps no chunk longer than a tick.
    for _ in 0..40 {
        for chunk in bounds.chunks() {
            sim.world.set_loaded(chunk, false);
        }
        sim.tick(100);
    }
    assert!(sim.engine.is_idle());
    assert_eq!(
        sim.engine.take_finished()[0].summary.changed,
        bounds.volume()
    );
}

#[test]
fn only_a_few_chunks_are_kept_for_an_edit() {
    let mut sim = Sim::new(4, 1);
    let bounds = area([0, 0, 0], [799, 15, 799]);
    for chunk in bounds.chunks() {
        sim.world.set_loaded(chunk, false);
    }
    sim.world.loads_per_slice = 40;
    sim.submit(1, Urgency::Bulk, fill(bounds, None, "dirt"));
    let summary = sim.finish().remove(0).summary;
    assert_eq!(summary.changed, bounds.volume());
    let (kept, most) = sim.world.kept();
    assert_eq!(kept, 0);
    // Of 2500: those ahead and those that are read but not written.
    assert!(most <= 256, "{most}");
}

#[test]
fn chunks_that_never_were_are_generated_only_if_wanted() {
    let bounds = area([0, 0, 0], [79, 15, 79]);
    let new = [ChunkPos::new(1, 1), ChunkPos::new(4, 0)];
    for (generate, left_out) in [(true, 0), (false, 2)] {
        let mut sim = Sim::new(4, 1);
        for chunk in new {
            sim.world.set_never_generated(chunk);
        }
        sim.world.set_loaded(ChunkPos::new(2, 2), false);
        sim.engine.submit(Edit {
            session: SessionId(1),
            urgency: Urgency::Bulk,
            operation: fill(bounds, None, "dirt"),
            entities: None,
            limit: None,
            generate,
            allowed: None,
            forbidden: None,
            breaker: None,
            payment: None,
            recorder: None,
            updates: None,
        });
        let summary = sim.finish().remove(0).summary;
        assert_eq!((summary.end, summary.not_loaded), (End::Done, left_out));
        assert_eq!(summary.changed, bounds.volume() - left_out * 4096);
    }
}

#[test]
fn a_flood_goes_on_in_chunks_that_were_not_loaded() {
    let mut sim = Sim::new(4, 1);
    let within = area([0, 0, 0], [159, 15, 159]);
    for chunk in within.chunks() {
        for y in 0..16 {
            sim.world
                .set_state(BlockPos::new(chunk.x * 16, y, chunk.z * 16), id("air"));
        }
        sim.world.set_loaded(chunk, false);
    }
    let start = BlockPos::new(3, 3, 3);
    let stone: StateSet = [id("stone")].into_iter().collect();
    let flood = Flood {
        start: Arc::new(BlockBox::new(start, start)),
        within: Arc::new(within),
        through: Through::Matching(Box::new(States::new(stone, &STATES))),
        steps: Steps::Around,
        limit: u64::MAX,
        holds_others: true,
        shared: Arc::default(),
    };
    let found = Arc::new(Mutex::new(0));
    let into = Arc::clone(&found);
    let search = flood.then(move |reached| {
        *into.lock().unwrap() = reached.blocks.map_or(0, |blocks| blocks.volume());
        None
    });
    sim.submit(1, Urgency::Bulk, search);
    let summary = finish_while_unloading(&mut sim, within, 1);
    assert_eq!((summary.end, summary.not_loaded), (End::Done, 0));
    assert_eq!(*found.lock().unwrap(), within.volume() - 100 * 16);
}

#[test]
fn an_edit_that_waits_for_chunks_can_be_cancelled_and_holds_up_no_other() {
    let mut sim = Sim::new(4, 1);
    let far = area([0, 0, 0], [799, 15, 79]);
    for chunk in far.chunks() {
        sim.world.set_loaded(chunk, false);
    }
    sim.world.loads_per_slice = 0;
    sim.submit(1, Urgency::Bulk, fill(far, None, "dirt"));
    let near = area([0, 0, 100], [99, 15, 199]);
    sim.submit(2, Urgency::Bulk, fill(near, None, "dirt"));
    for _ in 0..30 {
        sim.tick(16);
    }
    let finished = sim.engine.take_finished();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].summary.changed, near.volume());
    sim.engine.cancel(SessionId(1));
    assert!(sim.engine.is_idle());
    assert_eq!(sim.engine.take_finished()[0].summary.end, End::Cancelled);
    // Nobody would let go of what is still under way.
    sim.tick(16);
    sim.world.loads_per_slice = 64;
    assert_eq!(sim.world.arrived(), []);
    assert_eq!(sim.world.kept(), (0, 0));
    sim.world.loads_per_slice = 8;
    sim.submit(1, Urgency::Bulk, fill(far, None, "sand"));
    assert_eq!(sim.finish()[0].summary.changed, far.volume());
    assert_eq!(sim.world.kept().0, 0);
}

#[test]
fn a_survey_loads_chunks_and_takes_those_that_never_were_for_air() {
    let mut sim = Sim::new(4, 1);
    let bounds = area([0, 0, 0], [319, 31, 319]);
    for chunk in bounds.chunks() {
        sim.world.set_loaded(chunk, false);
    }
    sim.world.loads_per_slice = 40;
    sim.world.set_never_generated(ChunkPos::new(3, 4));
    let found = Arc::new(Mutex::new(Vec::new()));
    let slot = Arc::clone(&found);
    let survey = Survey {
        shape: Arc::new(bounds),
        mask: None,
        air: id("air"),
        look: StateCounts::default(),
        shared: Arc::default(),
    };
    let operation = survey.then(move |counts, _| slot.lock().unwrap().extend(counts.iter()));
    sim.engine.submit(Edit {
        session: SessionId(1),
        urgency: Urgency::Bulk,
        operation,
        entities: None,
        limit: None,
        generate: false,
        allowed: None,
        forbidden: None,
        breaker: None,
        payment: None,
        recorder: None,
        updates: None,
    });
    let summary = sim.finish().remove(0).summary;
    assert_eq!((summary.changed, summary.not_loaded), (0, 1));
    let missing = 16 * 32 * 16;
    let mut expected = [
        (id("air"), missing),
        (id("stone"), bounds.volume() - missing),
    ];
    expected.sort();
    assert_eq!(*found.lock().unwrap(), expected);
}

#[test]
fn reserved_chunks_are_not_in_use_and_new_edits_wait_for_them() {
    let [near, far] =
        [([0, 0, 0], [31, 15, 15]), ([64, 0, 0], [79, 15, 15])].map(|(min, max)| area(min, max));
    let mut sim = Sim::new(1, 1);
    sim.submit(1, Urgency::Bulk, fill(near, None, "dirt"));
    let chunks = [0, 1, 2, 3, 4].map(|x| ChunkPos::new(x, 0));
    // One that is ordered counts, whether it runs or not.
    assert_eq!(
        sim.engine.reserve(&mut sim.world, chunks.into()),
        chunks[2..]
    );
    sim.tick(0);
    assert_eq!(
        sim.engine.reserve(&mut sim.world, chunks.into()),
        chunks[2..]
    );
    sim.submit(2, Urgency::Interactive, fill(far, None, "sand"));
    for _ in 0..100 {
        sim.tick(16);
    }
    assert_eq!(count(&sim.world, near, id("dirt")), 32 * 16 * 16);
    assert_eq!(count(&sim.world, far, id("sand")), 0);
    assert!(!sim.engine.is_idle());
    sim.engine.release();
    sim.finish();
    assert_eq!(count(&sim.world, far, id("sand")), 16 * 16 * 16);
}
