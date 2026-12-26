//! Finding out what an edit would change.

use super::*;
use crate::engine::{Rehearsal, Rehearsed};

/// Over the edges of chunks and sections.
const MIN: [i32; 3] = [-3, 10, -3];
const MAX: [i32; 3] = [4, 20, 3];

type Heard = Arc<Mutex<Vec<Rehearsed>>>;

/// Protects what lies east of a block.
#[derive(Debug)]
struct West(i32);

impl Allowed for West {
    fn retain(&self, at: SectionPos, set: &mut BlockSet) {
        *set = set.iter().filter(|&i| at.block(i).x < self.0).collect();
    }
}

fn random() -> Operation {
    let context = landscape(3).1;
    Operation::Block(Box::new(Fill {
        shape: Arc::new(area(MIN, MAX)),
        mask: None,
        pattern: pattern::parse("40%stone,60%sand", &context).unwrap(),
        shared: Arc::clone(&context.shared),
    }))
}

fn edit(session: u128, operation: Operation, limit: Option<u64>) -> Edit {
    Edit {
        session: SessionId(session),
        urgency: Urgency::Interactive,
        operation,
        entities: None,
        limit,
        generate: false,
        allowed: Some(Box::new(West(2))),
        forbidden: None,
        breaker: None,
        payment: None,
        recorder: None,
        updates: None,
    }
}

fn asks(heard: &Heard, most: usize) -> Rehearsal {
    let heard = Arc::clone(heard);
    Rehearsal::new(most, move |found| heard.lock().unwrap().push(found))
}

fn all_blocks() -> Vec<BlockPos> {
    blocks(area(MIN, MAX)).collect()
}

fn found<const SMALL: bool>(limit: Option<u64>) {
    let mut sim = Simulation::<SMALL>::new(4, 5);
    let heard = Heard::default();
    let before = sim.world.clone();
    sim.engine
        .rehearse(edit(1, random(), limit), asks(&heard, 1000));
    assert_eq!(sim.finish().len(), 0, "no edit has ended");
    let is_as_before = |sim: &Simulation<SMALL>, at| sim.world.state(at) == before.state(at);
    assert!(all_blocks().into_iter().all(|at| is_as_before(&sim, at)));

    sim.engine.submit(edit(1, random(), limit));
    let changed = sim.finish()[0].summary.changed;
    let mut expected = all_blocks();
    expected.retain(|&at| !is_as_before(&sim, at));
    assert_eq!(expected.len() as u64, changed);
    assert!(limit.map_or(changed > 100, |limit| changed == limit));
    let Rehearsed::Blocks(mut blocks) = heard.lock().unwrap().remove(0) else {
        panic!("it fits");
    };
    let order = |at: &BlockPos| (at.x, at.y, at.z);
    blocks.sort_unstable_by_key(order);
    expected.sort_unstable_by_key(order);
    assert_eq!(blocks, expected);
}

#[test]
fn a_rehearsal_finds_what_the_edit_changes_and_changes_nothing() {
    for limit in [None, Some(50), Some(0)] {
        found::<false>(limit);
        found::<true>(limit);
    }
}

#[test]
fn too_many_blocks_failures_and_later_rehearsals_end_it() {
    let mut sim = Sim::new(4, 5);
    let (heard, dropped) = (Heard::default(), Heard::default());
    sim.engine
        .rehearse(edit(1, random(), None), asks(&heard, 20));
    sim.finish();
    assert_eq!(*heard.lock().unwrap(), [Rehearsed::TooMany(area(MIN, MAX))]);
    // One that has not begun and one that has are called off by the next.
    sim.engine
        .rehearse(edit(1, random(), None), asks(&dropped, 1000));
    sim.engine
        .rehearse(edit(1, random(), None), asks(&dropped, 1000));
    sim.tick(0);
    sim.engine
        .rehearse(edit(1, random(), None), asks(&heard, 1000));
    // That of somebody else goes on.
    sim.engine
        .rehearse(edit(2, random(), None), asks(&heard, 1000));
    sim.finish();
    assert_eq!(dropped.lock().unwrap().len(), 0);
    assert_eq!(heard.lock().unwrap().len(), 3);
    sim.engine
        .rehearse(edit(1, random(), None), asks(&dropped, 1000));
    sim.tick(0);
    sim.engine.end_all(&End::Stopped);
    sim.finish();
    assert_eq!(dropped.lock().unwrap().len(), 0);
}

#[test]
fn edits_go_first_and_never_wait_for_a_rehearsal() {
    let mut sim = Sim::new(4, 5);
    let heard = Heard::default();
    let sand = || fill(area(MIN, MAX), None, "sand");
    sim.engine
        .rehearse(edit(1, sand(), None), asks(&heard, 1000));
    sim.engine.submit(edit(2, sand(), None));
    assert_eq!(sim.finish().len(), 1);
    // It has seen the world as the edit has left it.
    assert_eq!(*heard.lock().unwrap(), [Rehearsed::Blocks(Vec::new())]);
    // Chunks can be reserved under it.
    sim.engine
        .rehearse(edit(1, sand(), None), asks(&heard, 1000));
    sim.tick(0);
    let chunk = ChunkPos::new(0, 0);
    assert_eq!(sim.engine.reserve(&mut sim.world, vec![chunk]), [chunk]);
    sim.engine.release();
    sim.finish();
}
