//! Edits with patterns and masks of another plugin, which can be busy, slow to come back or wrong.

use super::*;
use crate::foreign::tests::Plugin;
use crate::foreign::{Fault, Filled, NoAnswer, Wrong};
use crate::parse::Context;

const TICK_NS: u64 = 50_000_000;

/// The terrain of [`landscape`] and more stone around it.
fn hills<const SMALL: bool>(workers: usize, seed: u64) -> (Simulation<SMALL>, Context) {
    let (world, context) = landscape(5);
    let mut sim = Simulation::new(workers, seed);
    for at in blocks(area([-20, 0, -20], [35, 47, 35])) {
        if let Some(state) = world.state(at) {
            sim.world.set_state(at, state);
        }
    }
    (sim, context)
}

fn set(bounds: BlockBox, mask: &str, pattern: &str, context: &Context) -> Operation {
    Operation::Block(Box::new(Fill {
        shape: Arc::new(bounds),
        mask: (!mask.is_empty()).then(|| crate::mask::parse(mask, context).unwrap()),
        pattern: pattern::parse(pattern, context).unwrap(),
        shared: Arc::clone(&context.shared),
    }))
}

fn stone() -> u32 {
    id("stone").get().into()
}

/// Ticks of 50 ms until everything is over.
fn finish<const SMALL: bool>(sim: &mut Simulation<SMALL>) -> Vec<Finished> {
    for tick in 0.. {
        assert!(tick < 3000, "the engine does not come to an end");
        sim.tick(16);
        sim.clock.advance_ns(TICK_NS);
        if sim.engine.is_idle() {
            break;
        }
    }
    sim.executor.run_all();
    assert_eq!(sim.memory.used(), 0);
    sim.engine.take_finished()
}

/// What an edit makes of the hills, and how many blocks it changed.
fn outcome<const SMALL: bool>(
    (workers, busy): (usize, u32),
    (mask, pattern): (&str, &str),
) -> (Vec<Option<StateId>>, u64) {
    let (mut sim, mut context) = hills::<SMALL>(workers, 3);
    let mut plugin = Plugin::of(stone());
    plugin.busy = busy;
    plugin.give_to(&mut context);
    let bounds = area([-9, 2, -7], [20, 25, 12]);
    sim.submit(1, Urgency::Bulk, set(bounds, mask, pattern, &context));
    let summary = finish(&mut sim).remove(0).summary;
    assert_eq!(summary.end, End::Done);
    let after = blocks(bounds.grown(1)).map(|at| sim.world.state(at));
    (after.collect(), summary.changed)
}

#[test]
fn a_foreign_pattern_of_stone_is_the_edit_of_stone_however_often_its_plugin_is_busy() {
    let table = [
        (("", "stone"), ("", "#caves")),
        (("!stone", "stone"), ("!stone", "#my-terrain:caves[a]")),
        (("=(x+y+z+100)%2<1", "stone"), ("#even", "#caves")),
        (("=(x+y+z+100)%2", "stone"), ("!#even", "stone")),
        // In small pieces the formula makes it come in rows.
        (("=(x+z)%3", "stone"), ("=(x+z)%3", "#caves")),
    ];
    for (ours, foreign) in table {
        let expected = outcome::<false>((8, 0), ours);
        for (workers, busy) in [(1, 0), (8, 0), (1, 1), (8, 2)] {
            assert!(
                outcome::<false>((workers, busy), foreign) == expected,
                "{foreign:?}"
            );
        }
        for busy in [0, 1] {
            assert!(
                outcome::<true>((1, busy), foreign) == expected,
                "{foreign:?}"
            );
        }
    }
}

#[test]
fn an_edit_ends_after_five_seconds_with_a_plugin_that_stays_busy() {
    for has_mask in [false, true] {
        let (mut sim, mut context) = hills::<false>(4, 1);
        let mut plugin = Plugin::of(stone());
        plugin.busy = u32::MAX;
        plugin.give_to(&mut context);
        let bounds = area([-19, 2, -17], [300, 46, 200]);
        let (mask, pattern) = if has_mask {
            ("!#even", "dirt")
        } else {
            ("", "#caves")
        };
        let log = recorded(&mut sim, set(bounds, mask, pattern, &context), usize::MAX);
        // Others go on meanwhile.
        let other = area([400, 0, 0], [450, 20, 50]);
        sim.submit(2, Urgency::Bulk, fill(other, None, "sand"));
        let before = sim.world.clone();
        let mut finished = Vec::new();
        let start = sim.clock.now_ns();
        for _ in 0..90 {
            sim.tick(200);
            sim.clock.advance_ns(TICK_NS);
        }
        assert!(sim.clock.now_ns() - start < 5_000_000_000);
        finished.extend(sim.engine.take_finished());
        assert_eq!(finished.len(), 1);
        assert_eq!(count(&sim.world, other, id("sand")) as u64, other.volume());
        finished.extend(finish(&mut sim));
        let summary = &finished[1].summary;
        assert_eq!(summary.end, failed(Wrong::Busy));
        assert_eq!((summary.changed, log.lock().unwrap().old.len()), (0, 0));
        assert!(sim.clock.now_ns() - start < 7_000_000_000);
        assert!(blocks(bounds).all(|at| sim.world.state(at) == before.state(at)));
    }
}

fn failed(what: Wrong) -> End {
    End::Failed(Failure::Foreign(Fault {
        plugin: "my-terrain".to_owned(),
        what,
    }))
}

#[test]
fn an_edit_can_be_cancelled_while_its_plugin_is_busy() {
    let (mut sim, mut context) = hills::<false>(4, 1);
    let mut plugin = Plugin::of(stone());
    plugin.busy = u32::MAX;
    plugin.give_to(&mut context);
    let bounds = area([-19, 2, -17], [100, 46, 100]);
    sim.submit(1, Urgency::Bulk, set(bounds, "", "#caves", &context));
    for _ in 0..3 {
        sim.tick(100);
    }
    // As when the server stops: no slice comes any more.
    sim.engine.end_all(&End::Stopped);
    for _ in 0..3 {
        sim.executor.run_all();
        sim.engine.settle();
    }
    assert!(sim.engine.is_idle());
    assert_eq!(sim.engine.take_finished()[0].summary.end, End::Stopped);
    assert_eq!(sim.memory.used(), 0);
}

#[test]
fn an_error_in_the_middle_ends_the_edit_and_all_of_it_can_be_undone() {
    let wrong = || Filled {
        palette: vec![stone(), 65_000],
        blocks: vec![0; 8192],
    };
    let dirt = u32::from(id("dirt").get());
    let table: [(Result<Filled, NoAnswer>, Wrong); 3] = [
        (
            Err(NoAnswer::Said("lost the map".to_owned())),
            Wrong::Said("lost the map".to_owned()),
        ),
        (Err(NoAnswer::Gone), Wrong::Gone),
        (
            Ok(wrong()),
            Wrong::Nonsense("there is no block state 65000".to_owned()),
        ),
    ];
    for ((answer, what), workers) in table.into_iter().zip([1, 8, 8]) {
        let (mut sim, mut context) = hills::<false>(workers, 1);
        Plugin::new(move |request| {
            if request.section.x >= 40 {
                return answer.clone();
            }
            Ok(Filled {
                palette: vec![dirt],
                blocks: Vec::new(),
            })
        })
        .give_to(&mut context);
        let bounds = area([-19, 2, -17], [799, 17, 60]);
        let before = sim.world.clone();
        let operation = set(bounds, "", "#caves", &context);
        let log = recorded(&mut sim, operation, usize::MAX);
        let summary = finish(&mut sim).remove(0).summary;
        assert_eq!(summary.end, failed(what.clone()));
        assert!(summary.changed > 10_000);
        let log = log.lock().unwrap();
        assert_eq!(log.finished.as_ref(), Some(&summary));
        let is_unwritten = |at: BlockPos| log.unwritten.contains(&at.section());
        for at in blocks(bounds) {
            let (old, now) = (before.state(at), sim.world.state(at));
            if now != old {
                assert_eq!(now, Some(id("dirt")));
                assert!(at.x < 640 && !is_unwritten(at));
                assert_eq!(log.old.get(&at).copied(), old);
            }
        }
    }
}

#[test]
fn a_brush_on_chunks_of_a_running_foreign_edit_comes_after_it() {
    for (seed, busy) in [(1, 0), (2, 1), (3, 3)] {
        let (mut sim, mut context) = hills::<false>(4, seed);
        let mut plugin = Plugin::of(stone());
        plugin.busy = busy;
        plugin.give_to(&mut context);
        let bounds = area([-19, 2, -17], [200, 46, 200]);
        sim.submit(1, Urgency::Bulk, set(bounds, "", "#caves", &context));
        let mut brushes = Vec::new();
        for number in 0..12 {
            sim.tick(5);
            sim.clock.advance_ns(TICK_NS);
            let brush = area([number * 16, 10, 40], [number * 16 + 9, 19, 49]);
            let operation = fill(brush, Some("stone"), "sand");
            let session = 2 + number.unsigned_abs();
            sim.submit(session.into(), Urgency::Interactive, operation);
            sim.engine.read_interactive(&mut sim.world);
            brushes.push(brush);
        }
        let finished = finish(&mut sim);
        assert!(finished.iter().all(|f| f.summary.end == End::Done));
        // In each chunk a brush comes before the edit, which then buries it, or after it.
        let mut sand = 0;
        for brush in brushes {
            for chunk in brush.chunks() {
                let part = chunk.section(0).bounds().union(&chunk.section(2).bounds());
                let part = part.intersection(&brush).unwrap();
                let found = count(&sim.world, part, id("sand"));
                assert!(found == 0 || found as u64 == part.volume(), "{part:?}");
                sand += found;
            }
        }
        assert!(sand > 0);
        let rest = count(&sim.world, bounds, id("stone")) + sand;
        assert_eq!(rest as u64, bounds.volume());
    }
}
