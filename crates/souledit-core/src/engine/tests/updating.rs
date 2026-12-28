//! The updates of the game after an edit.

use std::collections::BTreeSet;

use super::*;
use crate::common::state::Direction;
use crate::engine::Updates;
use crate::op::Unsettled;
use crate::sim::SimDisk;
use crate::world::{MAX_UPDATED, UpdateKind};

/// Where nothing may be changed.
#[derive(Debug)]
struct Without(BlockBox);

impl Allowed for Without {
    fn retain(&self, at: SectionPos, set: &mut BlockSet) {
        set.subtract(&BlockSet::from_box(at, &self.0));
    }
}

fn updating(operation: Operation, updates: Updates) -> Edit {
    Edit {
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
        recorder: None,
        updates: Some(updates),
    }
}

/// The blocks that got updates of a kind, in this order.
fn updated(world: &SimWorld, kind: UpdateKind) -> Vec<BlockPos> {
    let calls = world.updated.iter().filter(|(of, _)| *of == kind);
    calls.flat_map(|(_, blocks)| blocks.clone()).collect()
}

fn set(blocks: impl IntoIterator<Item = BlockPos>) -> BTreeSet<[i32; 3]> {
    blocks.into_iter().map(|at| [at.x, at.y, at.z]).collect()
}

/// The blocks and the six around each.
fn with_those_around(blocks: &BTreeSet<[i32; 3]>) -> BTreeSet<[i32; 3]> {
    let around = blocks.iter().flat_map(|&[x, y, z]| {
        let at = BlockPos::new(x, y, z);
        Direction::ALL.map(|to| at.offset(to.offset()))
    });
    set(around).union(blocks).copied().collect()
}

#[test]
fn every_changed_block_gets_its_shape_before_any_tells_its_neighbours() {
    let bounds = area([-20, 5, -3], [40, 60, 20]);
    let run = |workers, bytes| {
        let folder = SimDisk::default();
        let mut sim = Sim::with(workers, 7, Memory::with_files(bytes, folder));
        // Not changed, so not updated.
        for at in blocks(area([0, 20, 0], [20, 30, 9])) {
            sim.world.set_state(at, id("dirt"));
        }
        sim.world.update_ns = 1_000;
        for chunk in bounds.grown(16).chunks() {
            sim.world.set_loaded(chunk, false);
        }
        sim.engine
            .submit(updating(fill(bounds, None, "dirt"), Updates::Changed));
        let summary = sim.finish().remove(0).summary;
        assert_eq!((summary.end, summary.not_loaded), (End::Done, 0));
        assert_eq!(summary.updated, summary.changed);
        assert!(sim.longest_ns < 12_000_000, "{}", sim.longest_ns);
        let first = sim
            .world
            .updated
            .iter()
            .rposition(|c| c.0 == UpdateKind::Shapes);
        let second = sim
            .world
            .updated
            .iter()
            .position(|c| c.0 == UpdateKind::Neighbors);
        assert!(first < second);
        let most = sim
            .world
            .updated
            .iter()
            .map(|(_, blocks)| blocks.len())
            .max();
        assert!(most.unwrap() <= MAX_UPDATED as usize);
        [UpdateKind::Shapes, UpdateKind::Neighbors].map(|kind| updated(&sim.world, kind))
    };
    let kept = area([0, 20, 0], [20, 30, 9]);
    let expected = set(blocks(bounds).filter(|&at| !kept.contains(at)));
    let [shapes, neighbors] = run(1, 256 << 20);
    assert_eq!(neighbors.len(), expected.len());
    // What stands beside a changed block takes a new shape too, also outside the edit.
    assert_eq!(set(shapes.clone()), with_those_around(&expected));
    assert_eq!(set(neighbors.clone()), expected);
    // With so little memory the marks go to disk, and more workers finish in another order.
    assert_eq!(run(8, 1_000), [shapes, neighbors]);
}

#[test]
fn only_blocks_that_are_not_settled_react_after_the_generator() {
    let mut sim = Sim::with(4, 7, Memory::with_files(256 << 20, SimDisk::default()));
    let bounds = area([0, 10, 0], [15, 20, 15]);
    let (kept, alone) = (BlockPos::new(3, 12, 3), BlockPos::new(9, 12, 9));
    // One is as it was, but something beside it changes; around the other nothing does.
    sim.world.set_state(kept, id("dirt"));
    for at in blocks(BlockBox::new(alone, alone).grown(1)) {
        sim.world.set_state(at, id("dirt"));
    }
    let (inside, beside) = (BlockPos::new(5, 15, 5), BlockPos::new(16, 15, 5));
    let far = BlockPos::new(30, 15, 5);
    let unsettled = Arc::new(Unsettled::default());
    unsettled.add([kept, alone, inside, beside, far]);
    sim.engine.submit(updating(
        fill(bounds, None, "dirt"),
        Updates::Unsettled(unsettled),
    ));
    assert_eq!(sim.finish().remove(0).summary.end, End::Done);
    let shapes = set(updated(&sim.world, UpdateKind::ShapesWithoutDrops));
    assert_eq!(shapes, set([kept, inside, beside]));
    for other in [UpdateKind::Shapes, UpdateKind::Neighbors] {
        assert_eq!(updated(&sim.world, other), []);
    }
}

#[test]
fn protected_blocks_and_those_beside_them_get_no_updates() {
    let bounds = area([0, 0, 0], [31, 31, 31]);
    let mut sim = Sim::new(4, 1);
    // One in the middle, one on the border of four chunks.
    let denied = [area([5, 15, 5], [5, 15, 5]), area([32, 3, 15], [32, 3, 16])];
    for (at, denied) in denied.into_iter().enumerate() {
        let edit = updating(
            fill(bounds, None, "stone"),
            Updates::Within(Arc::new(bounds)),
        );
        sim.world.updated.clear();
        sim.engine.submit(Edit {
            allowed: Some(Box::new(Without(denied))),
            ..edit
        });
        let summary = sim.finish().remove(0).summary;
        let near = with_those_around(&set(blocks(denied)));
        let expected = &set(blocks(bounds)) - &near;
        assert_eq!(set(updated(&sim.world, UpdateKind::Neighbors)), expected);
        let mut shapes = &with_those_around(&expected) - &near;
        // Nothing is below the world.
        shapes.retain(|&[_, y, _]| y >= 0);
        assert_eq!(set(updated(&sim.world, UpdateKind::Shapes)), shapes);
        assert_eq!((summary.changed, summary.left_out), (0, [7, 2][at]));
    }
}

#[test]
fn updates_stop_at_the_limit_at_the_end_of_the_world_and_when_cancelled() {
    let bounds = area([0, 0, 0], [31, 15, 15]);
    let within = || {
        updating(
            fill(bounds, None, "stone"),
            Updates::Within(Arc::new(bounds)),
        )
    };
    let mut sim = Sim::new(2, 1);
    sim.engine.submit(Edit {
        limit: Some(5_000),
        ..within()
    });
    let summary = sim.finish().remove(0).summary;
    assert_eq!((summary.end, summary.updated), (End::LimitReached, 5_000));

    let beside = ChunkPos::new(-1, 0);
    sim.world.set_never_generated(beside);
    sim.engine.submit(Edit {
        generate: false,
        ..within()
    });
    let summary = sim.finish().remove(0).summary;
    assert_eq!((summary.end, summary.not_loaded), (End::Done, 1));
    assert_eq!(summary.updated, 8_192 - 256);

    sim.world.update_ns = 100_000;
    sim.engine.submit(within());
    while !sim.engine.progress().next().is_some_and(|p| p.is_updating) {
        sim.tick(16);
    }
    sim.engine.cancel(SessionId(1));
    let summary = sim.finish().remove(0).summary;
    assert_eq!((summary.end, summary.updated), (End::Cancelled, 0));
}

#[test]
fn light_is_asked_for_chunk_by_chunk_without_reading_blocks() {
    let mut sim = Sim::new(2, 1);
    let bounds = area([-30, 0, 5], [100, 40, 60]);
    for chunk in bounds.chunks().filter(|chunk| chunk.x % 2 == 0) {
        sim.world.set_loaded(chunk, false);
    }
    let missing = ChunkPos::new(2, 1);
    sim.world.set_never_generated(missing);
    let light = || Edit {
        generate: false,
        allowed: Some(Box::new(Without(bounds))),
        ..updating(fill(bounds, None, "dirt"), Updates::Light(Arc::new(bounds)))
    };
    sim.engine.submit(light());
    sim.tick(16);
    // The world takes no more at once, and the edit waits.
    assert!(sim.world.relit.len() <= 8);
    assert!(sim.engine.progress().next().unwrap().is_relighting);
    let summary = sim.finish().remove(0).summary;
    let mut relit = std::mem::take(&mut sim.world.relit);
    relit.sort_unstable_by_key(|chunk| (chunk.x, chunk.z));
    let mut expected: Vec<_> = bounds.chunks().filter(|&chunk| chunk != missing).collect();
    expected.sort_unstable_by_key(|chunk| (chunk.x, chunk.z));
    assert_eq!(relit, expected);
    assert_eq!((summary.end, summary.not_loaded), (End::Done, 1));
    let done = (summary.updated, summary.changed, summary.left_out);
    assert_eq!(done, (expected.len() as u64, 0, 0));
    assert_eq!(sim.world.kept().0, 0);

    sim.engine.submit(light());
    sim.tick(16);
    sim.engine.cancel(SessionId(1));
    let summary = sim.finish().remove(0).summary;
    assert_eq!(summary.end, End::Cancelled);
    assert_eq!(summary.updated, sim.world.relit.len() as u64);
}
