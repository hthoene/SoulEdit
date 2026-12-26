//! Edits that keep more of the old world than fits into memory.

use super::*;
use crate::common::biome::BiomeId;
use crate::common::pos::BlockIndex;
use crate::engine::waiting::{Packed, Shelf};
use crate::history::Storage;
use crate::sim::SimDisk;

const BOUNDS: ([i32; 3], [i32; 3]) = ([0, 0, 0], [159, 63, 159]);

/// Dirt in stone, some chests and another biome here and there.
fn fill_world(sim: &mut Sim, seed: u64) {
    let mut rng = Rng::new(seed);
    for at in blocks(area(BOUNDS.0, BOUNDS.1)) {
        match rng.below(600) {
            0..200 => sim.world.set_state(at, id("dirt")),
            200 => {
                let number = i32::try_from(rng.below(1000)).unwrap();
                let data = [("number".into(), Tag::Int(number))].into_iter().collect();
                sim.world.set_state(at, id("chest"));
                let entity = BlockEntity {
                    block: at.index(),
                    data: EncodedCompound::new(&data).unwrap(),
                };
                sim.world.set_block_entity(at, entity);
            }
            201 => sim.world.set_biome(at, BiomeId::new(7).unwrap()),
            _ => {}
        }
    }
}

fn spread(reach: Reach, offset: [i32; 3]) -> Spread {
    Spread {
        bounds: area(BOUNDS.0, BOUNDS.1),
        dirt: id("dirt"),
        offset,
        reach,
    }
}

#[test]
fn old_sections_that_wait_are_packed_and_go_to_disk_when_memory_is_short() {
    let everything = Reach {
        biomes: true,
        ..Reach::area(area(BOUNDS.0, BOUNDS.1))
    };
    let table = [
        (everything, [-70, 9, 120], 3 << 20, false),
        (everything, [-70, 9, 120], 640 << 10, true),
        (Reach::blocks(20), [20, -3, -17], 448 << 10, true),
    ];
    let cases = (0..)
        .zip(table)
        .flat_map(|(seed, case)| [(seed, case, false), (seed, case, true)]);
    side_by_side(
        cases,
        |(seed, (reach, offset, limit, needs_disk), column)| {
            let disk = SimDisk::default();
            let mut sim = Sim::with(4, seed, Memory::with_files(limit, disk.clone()));
            fill_world(&mut sim, seed);
            let before = sim.world.clone();
            let operation = spread(reach, offset);
            let expected: HashMap<BlockPos, StateId> = blocks(operation.bounds)
                .filter(|&at| operation.matches(&before, at))
                .map(|at| (at, before.state(at).unwrap()))
                .collect();
            let operation = if column {
                Operation::Column(Box::new(operation))
            } else {
                Operation::Block(Box::new(operation))
            };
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
                    fail_after: usize::MAX,
                })),
                updates: None,
            });
            let mut most = 0;
            while !sim.engine.is_idle() || most == 0 {
                sim.tick(16);
                most = most.max(sim.memory.used());
            }
            sim.executor.run_all();
            assert_eq!(sim.memory.used(), 0);
            // What a chunk needs at once is always read.
            if reach.area.is_some() {
                assert!(most <= limit + limit / 10, "{most} of {limit}");
            }
            assert_eq!(disk.steps() > 0, needs_disk, "{limit}");
            assert_eq!(disk.names().unwrap(), Vec::<String>::new());

            let log = log.lock().unwrap();
            // Whatever was unpacked equals what is there.
            assert_eq!(log.corrected, 0);
            let is_known = log.old == expected;
            assert!(is_known);
            let summary = &sim.engine.take_finished()[0].summary;
            assert_eq!(summary.changed, expected.len() as u64);
            let sand = id("sand");
            assert!(blocks(area(BOUNDS.0, BOUNDS.1)).all(|at| {
                let old = before.state(at);
                let new = expected.get(&at).map_or(old, |_| Some(sand));
                sim.world.state(at) == new
            }));
        },
    );
}

#[test]
fn an_edit_whose_old_sections_find_no_place_changes_nothing() {
    let disk = SimDisk::default();
    disk.set_room(100 << 10);
    let mut sim = Sim::with(4, 1, Memory::with_files(640 << 10, disk.clone()));
    fill_world(&mut sim, 1);
    let before = count(&sim.world, area(BOUNDS.0, BOUNDS.1), id("dirt"));
    let reach = Reach::area(area(BOUNDS.0, BOUNDS.1));
    let operation = Operation::Block(Box::new(spread(reach, [5, 5, 5])));
    sim.submit(1, Urgency::Bulk, operation);
    let summary = sim.finish().remove(0).summary;
    let full = End::Failed(Failure::Record(RecordError::DiskFull));
    assert_eq!((summary.end, summary.changed), (full, 0));
    let after = count(&sim.world, area(BOUNDS.0, BOUNDS.1), id("dirt"));
    assert_eq!(after, before);
    assert_eq!(disk.names().unwrap(), Vec::<String>::new());
}

#[test]
fn packing_keeps_all_that_a_section_holds() {
    let mut sim = Sim::new(1, 1);
    fill_world(&mut sim, 3);
    let heights = 0..=3;
    let sections: Vec<_> = heights
        .map(|y| sim.world.section(SectionPos::new(1, y, 2)).unwrap().clone())
        .collect();
    for limit in [1 << 20, 0] {
        let memory = Arc::new(Memory::with_files(limit, SimDisk::default()));
        let shelf = Arc::new(Shelf::new(Arc::clone(&memory)));
        let (packed, _permit) = Packed::new(&sections, &memory, &shelf).unwrap();
        assert_eq!(
            packed.state(0, BlockIndex::at(1, 1, 1)).is_some(),
            limit > 0
        );
        for old in &sections {
            let new = packed.unpack(old.y).unwrap().unwrap();
            assert!(new.blocks == old.blocks && new.biomes == old.biomes);
            assert_eq!(new.block_entities, old.block_entities);
        }
        assert!(packed.unpack(4).unwrap().is_none());
    }
}
