//! Brushes in front of, at the front of, inside and behind an edit that is at work.

use super::*;
use crate::world::WorldAccess;

const BOUNDS: ([i32; 3], [i32; 3]) = ([0, 0, 0], [79, 31, 79]);

/// Sand where there is dirt somewhere else.
fn huge(reach: Reach, offset: [i32; 3]) -> Spread {
    Spread {
        bounds: everything(),
        dirt: id("dirt"),
        offset,
        reach,
    }
}

fn everything() -> BlockBox {
    area(BOUNDS.0, BOUNDS.1)
}

/// Dirt in a third of the blocks of each section.
fn dirt(seed: u64) -> Vec<(ChunkPos, Vec<SectionContent>)> {
    let mut rng = Rng::new(seed);
    let mut section = |y| {
        let mut new = SectionContent::keep(y);
        let all = crate::common::pos::BlockIndex::all();
        let set: BlockSet = all.filter(|_| rng.below(3) == 0).collect();
        new.blocks.fill_set(&set, id("dirt"));
        new
    };
    let chunks = everything().chunks();
    chunks
        .map(|chunk| {
            (
                chunk,
                everything().section_heights().map(&mut section).collect(),
            )
        })
        .collect()
}

/// An engine that reads little ahead, so that a small edit is a huge one for it.
fn sim<const SMALL: bool>(
    seed: u64,
    dirt: &[(ChunkPos, Vec<SectionContent>)],
    bytes: usize,
) -> Simulation<SMALL> {
    let workers = if SMALL { 1 } else { 4 };
    let mut sim = Simulation::with_memory(workers, seed, bytes);
    let settings = Settings {
        read_ahead_ticks: 1,
        ..Settings::default()
    };
    sim.engine = Engine::new(
        Shared(Rc::clone(&sim.executor)),
        Arc::clone(&sim.memory),
        settings,
    );
    for (chunk, sections) in dirt {
        sim.world.write(*chunk, sections).unwrap();
    }
    sim.world.write_ns = 200;
    sim
}

/// Starts a brush as a click does and answers after how many slices it is over.
fn click<const SMALL: bool>(sim: &mut Simulation<SMALL>, brush: Operation) -> usize {
    sim.submit(2, Urgency::Interactive, brush);
    sim.engine.read_interactive(&mut sim.world);
    for slices in 0..1000 {
        // The workers have the rest of the tick for what is urgent, and each urgent job passes on
        // its result. With small pieces a worker may not come to it at all: the engine has to help.
        while !SMALL && sim.executor.run_one() {
            sim.engine.settle();
        }
        let is_over = |f: &Finished| f.session == SessionId(2) && f.summary.end == End::Done;
        if sim.engine.take_finished().iter().any(is_over) {
            return slices;
        }
        sim.tick(0);
    }
    panic!("the brush does not come to an end");
}

/// Turns a part of the world into what the huge edit makes of `old`.
fn compute(world: &mut SimWorld, old: &SimWorld, huge: &Spread, part: BlockBox) {
    let part = part.intersection(&huge.bounds);
    for at in part.into_iter().flat_map(blocks) {
        let state = if huge.matches(old, at) {
            id("sand")
        } else {
            old.state(at).unwrap()
        };
        world.set_state(at, state);
    }
}

/// Clicks at every stage of a huge edit and compares with doing one after the other.
fn click_everywhere(reach: Reach, offset: [i32; 3]) {
    click_with::<false>(reach, offset);
    click_with::<true>(reach, offset);
}

fn click_with<const SMALL: bool>(reach: Reach, offset: [i32; 3]) {
    let (sand, log) = (id("sand"), id("oak_log"));
    let edit = huge(reach, offset);
    let dirt = dirt(1);
    let before = sim::<SMALL>(0, &dirt, 64 << 20).world;
    let mut huge_only = before.clone();
    compute(&mut huge_only, &before, &edit, everything());
    let (mut firsts, mut lasts) = (0, 0);
    for start in 0..8 {
        let mut sim = sim::<SMALL>(start, &dirt, 64 << 20);
        let mut rng = Rng::new(start);
        let operation = Operation::Block(Box::new(huge(reach, offset)));
        let huge_log = recorded(&mut sim, operation, usize::MAX);
        for _ in 0..start {
            sim.tick(rng.below(12) as usize);
        }
        let mut place = || i32::try_from(rng.below(60)).unwrap();
        let (x, z) = (place(), place());
        let brush_area = area([x, 9, z], [x + 14, 20, z + 14]);
        // One replaces what the huge edit has brought, the other one everything.
        let from = start.is_multiple_of(2).then_some("sand");
        let slices = click(&mut sim, fill(brush_area, from, "oak_log"));
        assert!(slices <= 2, "{reach:?}, start {start}: {slices} ticks");
        sim.finish();

        // The chunks in which the brush came first, seen by what is there now.
        let is_first = |chunk: &ChunkPos| {
            let here = blocks(brush_area).filter(|at| at.section().chunk() == *chunk);
            let mut states = here.map(|at| sim.world.state(at).unwrap());
            match from {
                // Before the huge edit there was no sand to replace.
                Some(_) => states.all(|state| state != log),
                None => states.any(|state| state == sand),
            }
        };
        let (first, last): (Vec<_>, Vec<_>) = brush_area.chunks().partition(is_first);
        firsts += first.len();
        lasts += last.len();
        let brush = |world: &mut SimWorld, at: BlockPos| {
            if from.is_none() || world.state(at) == Some(sand) {
                world.set_state(at, log);
            }
        };
        let (first, last): (Vec<_>, Vec<_>) =
            blocks(brush_area).partition(|at| first.contains(&at.section().chunk()));
        let mut old = before.clone();
        for at in first {
            brush(&mut old, at);
        }
        // Only here can the huge edit have seen the brush.
        let mut expected = huge_only.clone();
        let back = offset.map(|by| -by);
        let seen = BlockBox::new(brush_area.min().offset(back), brush_area.max().offset(back));
        for part in [brush_area, seen] {
            compute(&mut expected, &old, &edit, part);
        }
        for at in last {
            brush(&mut expected, at);
        }
        for chunk in everything().chunks() {
            for at in everything().section_heights().map(|y| chunk.section(y)) {
                let [now, then] = [&sim.world, &expected].map(|w| &w.section(at).unwrap().blocks);
                assert!(now == then, "{reach:?}, start {start}, {at:?}");
            }
        }
        // Nothing had to be corrected: the edits know of each other.
        assert_eq!(huge_log.lock().unwrap().corrected, 0);
    }
    assert!(firsts > 0 && lasts > 3, "{firsts} {lasts}");
}

#[test]
fn a_brush_is_done_within_two_ticks_wherever_a_huge_edit_is() {
    click_everywhere(Reach::NONE, [0, 0, 0]);
}

#[test]
fn a_brush_does_not_wait_for_an_edit_that_looks_at_neighbors() {
    click_everywhere(Reach::blocks(1), [1, 0, -1]);
}

#[test]
fn a_brush_does_not_wait_for_an_edit_that_looks_far() {
    click_everywhere(Reach::blocks(20), [-20, 3, 17]);
}

#[test]
fn a_brush_does_not_wait_for_an_edit_that_reads_whole_columns() {
    click_everywhere(Reach::columns(3), [2, 20, -3]);
}

#[test]
fn a_brush_does_not_wait_for_an_edit_that_reads_everything_first() {
    click_everywhere(Reach::area(everything()), [60, 0, -50]);
}

#[test]
fn brushes_crowd_around_the_front_of_edits_and_all_come_to_an_end() {
    crowd::<false>();
    crowd::<true>();
}

fn crowd<const SMALL: bool>() {
    let table = [
        Reach::NONE,
        Reach::blocks(20),
        Reach::columns(1),
        Reach::area(everything()),
    ];
    let dirt = dirt(2);
    for seed in 0..8 {
        let mut rng = Rng::new(seed);
        let bytes = [300 << 10, 3 << 20, 64 << 20][rng.below(3) as usize];
        let mut sim = sim::<SMALL>(seed, &dirt, bytes);
        let mut logs = Vec::new();
        for session in 0..60 {
            let mut place = || i32::try_from(rng.below(59)).unwrap();
            let (x, z) = (place(), place());
            let (urgency, operation) = if session % 15 == 0 {
                let reach = table[rng.below(4) as usize];
                (Urgency::Bulk, huge(reach, [1, 0, 1]))
            } else {
                let mut brush = huge(Reach::blocks(rng.below(3) * 9), [0, 1, 0]);
                brush.bounds = area([x, 9, z], [x + 20, 14, z + 20]);
                (Urgency::Interactive, brush)
            };
            let log = Arc::new(Mutex::new(Log::default()));
            logs.push(Arc::clone(&log));
            sim.engine.submit(Edit {
                session: SessionId(session),
                urgency,
                operation: Operation::Block(Box::new(operation)),
                entities: None,
                limit: (rng.below(3) == 0).then(|| u64::from(rng.below(30_000))),
                generate: true,
                allowed: None,
                forbidden: None,
                breaker: None,
                payment: None,
                recorder: Some(Box::new(TestRecorder {
                    log,
                    fail_after: usize::MAX,
                })),
                updates: None,
            });
            sim.engine.read_interactive(&mut sim.world);
            sim.tick(4);
            if rng.below(12) == 0 {
                let session = rng.below(u32::try_from(session).unwrap() + 1);
                sim.engine.cancel(SessionId(session.into()));
            }
        }
        sim.finish();
        // Each one recorded what was there when it wrote, whoever was before it.
        let corrected = logs.iter().filter(|log| log.lock().unwrap().corrected > 0);
        assert_eq!(corrected.count(), 0, "seed {seed}");
    }
}

#[test]
fn a_limit_holds_where_a_brush_had_chunks_computed_out_of_turn() {
    let dirt = dirt(3);
    for start in 1..8 {
        let mut sim = sim::<false>(start, &dirt, 64 << 20);
        let reach = Reach::area(everything());
        sim.engine.submit(Edit {
            session: SessionId(1),
            urgency: Urgency::Bulk,
            operation: Operation::Block(Box::new(huge(reach, [3, 0, 0]))),
            entities: None,
            limit: Some(25_000),
            generate: true,
            allowed: None,
            forbidden: None,
            breaker: None,
            payment: None,
            recorder: None,
            updates: None,
        });
        for _ in 0..start {
            sim.tick(12);
        }
        let brush = area([50, 9, 50], [70, 20, 70]);
        click(&mut sim, fill(brush, None, "oak_log"));
        sim.finish();
        assert_eq!(
            count(&sim.world, brush, id("oak_log")) as u64,
            brush.volume()
        );
        let changed = count(&sim.world, everything(), id("sand"));
        assert!((15_000..=25_000).contains(&changed), "{changed}");
    }
}
