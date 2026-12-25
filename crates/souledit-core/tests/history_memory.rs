//! Writing and reading history takes the same memory however large the edit is. Alone in its
//! program, because the allocator counts for all threads.

use std::path::PathBuf;
use std::sync::Arc;

use souledit_core::common::biome::BiomeTable;
use souledit_core::common::pos::{BlockBox, BlockIndex, BlockPos, ChunkPos};
use souledit_core::common::section::{BlockSet, SectionContent};
use souledit_core::common::state::StateId;
use souledit_core::engine::{Change, End, Recorder, Summary};
use souledit_core::history::{Direction, EditInfo, Folder, History, KeepLimits, Tables};
use souledit_core::op::Operation;
use souledit_core::sim::{SimClock, SimWorld, states};
use souledit_core::world::WorldAccess;

#[global_allocator]
static ALLOC: alloc_counter::Counting = alloc_counter::Counting;

/// The most memory while so many chunks are recorded, and while they are taken back.
#[allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a failure fails the test"
)]
fn peaks(chunks: i32) -> [usize; 2] {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("memory-{chunks}"));
    let history = History::open(Folder::new(&folder)).unwrap();
    history.clear().unwrap();
    let tables = Tables {
        states: Arc::new(states()),
        biomes: Arc::new(BiomeTable::new(["minecraft:plains"])),
        upgrade: None,
    };
    let info = EditInfo {
        id: 1,
        player: 1,
        time_ms: 0,
        seed: 0,
        bounds: BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(0, 0, 0)),
        world: "minecraft:overworld".to_owned(),
        command: "//set".to_owned(),
    };
    let limits = KeepLimits {
        age_ms: u64::MAX,
        bytes: u64::MAX,
        edits: u64::MAX,
    };
    let state = |id| StateId::new(id).unwrap();
    let choices: Vec<_> = (0..20).map(state).collect();
    let content = |step: usize| {
        let pick = |i: BlockIndex| ((i.get() * step) >> 3) % 20;
        let section = |y| {
            let mut content = SectionContent::keep(y);
            content.blocks.fill_with(&BlockSet::FULL, &choices, pick);
            content
        };
        (0..16).map(section).collect::<Vec<_>>()
    };
    let (old, new) = (content(7919), content(104_729));
    let mut recorder = history.recorder(info, tables.clone(), limits);
    let at = |number| ChunkPos::new(number % 50, number / 50);
    let ((), writing) = alloc_counter::measure(|| {
        for number in 0..chunks {
            let changes = old.iter().zip(&new).map(|(old, new)| Change { old, new });
            let changes: Vec<_> = changes.collect();
            recorder.record(at(number), &changes).unwrap();
        }
    });
    let summary = Summary {
        end: End::Done,
        changed: 1,
        entities: 0,
        left_out: 0,
        not_loaded: 0,
        updated: 0,
        unpaid: Vec::new(),
        took_ns: 0,
    };
    recorder.finish(&summary, &[]).unwrap();

    let mut world = SimWorld::new(0..=15, state(0), SimClock::default());
    let mut into: Vec<_> = (0..=15).map(SectionContent::keep).collect();
    // The same chunk again and again, since the world of the test would grow otherwise.
    world.write(at(0), &new).unwrap();
    let ((), reading) = alloc_counter::measure(|| {
        let replay = history.replay(Direction::Undo, &tables);
        let replay = replay.unwrap().unwrap();
        let Operation::Column(operation) = &replay.operation else {
            panic!("an undo goes by chunks");
        };
        for number in 0..chunks {
            for section in &mut into {
                section.reset(section.y);
            }
            operation.compute(at(number), &world, &mut into);
        }
    });
    history.clear().unwrap();
    [writing.peak_bytes, reading.peak_bytes]
}

#[test]
fn memory_does_not_grow_with_the_edit() {
    let (small, large) = (peaks(30), peaks(150));
    // Only a few bytes per chunk, to find it in the file.
    for (small, large) in small.into_iter().zip(large) {
        assert!(large < small + 120 * 64, "{small} and {large} bytes");
        assert!(large < 4 << 20, "{large} bytes");
    }
}
