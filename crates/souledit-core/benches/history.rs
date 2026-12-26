//! Speed of writing and reading the history on a real disk, per chunk of 24 sections, and its size
//! per changed block.

use std::hint::black_box;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use criterion::{BatchSize, Criterion, Throughput, criterion_group, criterion_main};
use souledit_core::common::biome::BiomeTable;
use souledit_core::common::pos::{BlockBox, BlockIndex, BlockPos, ChunkPos};
use souledit_core::common::section::{BlockSet, Section, SectionContent};
use souledit_core::common::state::{StateId, StateSet};
use souledit_core::common::testing::Rng;
use souledit_core::engine::{Change, End, Recorder, Summary};
use souledit_core::history::{Direction, EditInfo, Folder, History, KeepLimits, Tables};
use souledit_core::op::Operation;
use souledit_core::sim::{SimClock, SimWorld, states};
use souledit_core::world::WorldAccess;

const CHUNKS: i32 = 64;
const SECTIONS: i32 = 24;

struct Case {
    name: &'static str,
    /// Old and new sections of each chunk.
    chunks: Vec<(ChunkPos, Vec<SectionContent>, Vec<SectionContent>)>,
    changed: u64,
}

#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn id(n: u32) -> StateId {
    StateId::new(n).expect("a small number")
}

/// Ground of a few layers with ores as small clusters, and air in the upper third.
#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn terrain(rng: &mut Rng, y: i32) -> SectionContent {
    let mut content = SectionContent::keep(y);
    if y >= SECTIONS * 2 / 3 {
        content.blocks.fill(id(0));
        return content;
    }
    let palette: Vec<_> = (2..14).map(id).collect();
    let mut indices: Vec<_> = BlockIndex::all()
        .map(|i| u16::from(i.get() > 2048 && y % 4 == 3))
        .collect();
    for _ in 0..40 {
        let (start, kind) = (rng.below(4090) as usize, 2 + rng.below(10));
        let kind = u16::try_from(kind).expect("a small number");
        for at in [0, 1, 2, 16, 17, 256, 257] {
            if let Some(block) = indices.get_mut(start + at) {
                *block = kind;
            }
        }
    }
    let mut blocks = Section::uniform(id(0));
    blocks.load(&palette, &indices).expect("a valid section");
    content.blocks = blocks;
    content
}

fn case(name: &'static str, change: impl Fn(&SectionContent, &mut SectionContent)) -> Case {
    let mut rng = Rng::new(5);
    let mut changed = 0;
    let chunks = (0..CHUNKS).map(|at| {
        let old: Vec<_> = (0..SECTIONS).map(|y| terrain(&mut rng, y)).collect();
        let new = old.iter().map(|old| {
            let mut new = SectionContent::keep(old.y);
            change(old, &mut new);
            changed += u64::from(new.blocks.keep_unchanged(&old.blocks).count());
            new
        });
        let new = new.collect();
        (ChunkPos::new(at % 8, at / 8), old, new)
    });
    let chunks = chunks.collect();
    Case {
        name,
        chunks,
        changed,
    }
}

#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn record(case: &Case, history: &History<Folder>, tables: &Tables) {
    let corner = |xz, y| BlockPos::new(xz, y, xz);
    let info = EditInfo {
        id: 1,
        player: 1,
        time_ms: 0,
        seed: 0,
        bounds: BlockBox::new(corner(0, 0), corner(127, SECTIONS * 16 - 1)),
        world: "minecraft:overworld".to_owned(),
        command: "//set stone".to_owned(),
    };
    let limits = KeepLimits {
        age_ms: u64::MAX,
        bytes: u64::MAX,
        edits: u64::MAX,
    };
    let mut recorder = history.recorder(info, tables.clone(), limits);
    for (chunk, old, new) in &case.chunks {
        let changes = old.iter().zip(new).map(|(old, new)| Change { old, new });
        let changes: Vec<_> = changes.collect();
        recorder.record(*chunk, &changes).expect("room on the disk");
    }
    let summary = Summary {
        end: End::Done,
        changed: case.changed,
        entities: 0,
        left_out: 0,
        not_loaded: 0,
        updated: 0,
        unpaid: Vec::new(),
        took_ns: 0,
    };
    recorder.finish(&summary, &[]).expect("room on the disk");
}

#[allow(
    clippy::expect_used,
    clippy::print_stderr,
    clippy::cast_precision_loss,
    reason = "a benchmark may stop and talk"
)]
fn history(c: &mut Criterion) {
    let biomes = BiomeTable::new(["minecraft:plains"]);
    let tables = Tables {
        states: Arc::new(states()),
        biomes: Arc::new(biomes),
        upgrade: None,
    };
    let ores: StateSet = (4..14).map(id).collect();
    let mix: Vec<_> = (2..6).map(id).collect();
    let cases = [
        case("set", |_, new| new.blocks.fill(id(2))),
        case("replace_ores", |old, new| {
            new.blocks.fill_set(&old.blocks.matching(&ores), id(2));
        }),
        case("random_mix", |_, new| {
            let mut rng = Rng::new(9);
            let pick = |_| rng.below(4) as usize;
            new.blocks.fill_with(&BlockSet::FULL, &mix, pick);
        }),
    ];
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("history");
    let mut group = c.benchmark_group("history");
    group
        .sample_size(10)
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(2));
    for case in &cases {
        let history = History::open(Folder::new(&path)).expect("a folder");
        history.clear().expect("a folder");
        group.throughput(Throughput::Elements(case.changed));
        group.bench_function(format!("write_{}", case.name), |b| {
            b.iter_batched(
                || history.clear().expect("a folder"),
                |()| record(case, &history, &tables),
                BatchSize::PerIteration,
            );
        });
        history.clear().expect("a folder");
        record(case, &history, &tables);
        let bytes = history.entries().iter().map(|e| e.bytes).sum::<u64>();
        eprintln!(
            "{}: {} blocks, {bytes} bytes, {:.3} bytes per block",
            case.name,
            case.changed,
            bytes as f64 / case.changed as f64
        );

        let heights = 0..=SECTIONS - 1;
        let mut world = SimWorld::new(heights.clone(), id(0), SimClock::default());
        for (chunk, old, new) in &case.chunks {
            world.write(*chunk, old).expect("a valid chunk");
            world.write(*chunk, new).expect("a valid chunk");
        }
        let mut new: Vec<_> = heights.map(SectionContent::keep).collect();
        group.bench_function(format!("undo_{}", case.name), |b| {
            b.iter(|| {
                let replay = history.replay(Direction::Undo, &tables);
                let replay = replay.expect("a whole file").expect("an edit");
                let Operation::Column(operation) = &replay.operation else {
                    return;
                };
                for (chunk, ..) in &case.chunks {
                    for section in &mut new {
                        section.reset(section.y);
                    }
                    operation.compute(*chunk, &world, black_box(&mut new));
                }
            });
        });
        history.clear().expect("a folder");
    }
    group.finish();
}

criterion_group!(benches, history);
criterion_main!(benches);
