//! How long it takes to find what was changed at a place among 100,000 edits of ten players on a real
//! disk, and what the list of all edits costs an edit as small as that of a brush.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use criterion::{Criterion, criterion_group, criterion_main};
use souledit_core::common::biome::BiomeTable;
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::section::SectionContent;
use souledit_core::common::state::StateId;
use souledit_core::common::testing::Rng;
use souledit_core::engine::{Change, End, Recorder, Summary};
use souledit_core::history::{
    EditInfo, Folder, Histories, History, Inspection, KeepLimits, Ledger, Rollback, Tables, Whose,
};
use souledit_core::op::{SearchOperation, SearchStep};
use souledit_core::sim::{SimClock, SimWorld, states};

const PLAYERS: u32 = 10;
const EDITS: u32 = 100_000;
/// The edits lie in a square so wide, some 20 in each chunk.
const WIDTH: u32 = 1_120;
const WORLD: &str = "minecraft:overworld";

/// The folders of the players.
#[derive(Debug)]
struct Homes(PathBuf);

impl Histories<Folder> for Homes {
    fn names(&self) -> io::Result<Vec<String>> {
        Ok((0..PLAYERS).map(|player| player.to_string()).collect())
    }

    fn folder(&self, name: &str) -> Folder {
        Folder::new(self.0.join(name))
    }
}

fn open(path: &Path) -> Arc<Ledger<Folder>> {
    Ledger::new(Folder::new(path), Homes(path.to_owned()))
}

/// An edit of 5 blocks along each side.
#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn edit(history: &History<Folder>, tables: &Tables, id: u128, at: BlockPos) {
    let bounds = BlockBox::new(at, at.offset([4, 4, 4]));
    let info = EditInfo {
        id,
        player: 1,
        time_ms: u64::try_from(id).unwrap_or_default(),
        seed: 0,
        bounds,
        world: WORLD.to_owned(),
        command: "//set dirt".to_owned(),
    };
    let limits = KeepLimits {
        age_ms: u64::MAX,
        bytes: u64::MAX,
        edits: u64::MAX,
    };
    let state = |n| StateId::new(n).expect("a small number");
    let mut recorder = history.recorder(info, tables.clone(), limits);
    for chunk in bounds.chunks() {
        let old = SectionContent::keep(4);
        let (mut old, mut new) = (old.clone(), old);
        let own = souledit_core::common::section::BlockSet::from_box(chunk.section(4), &bounds);
        old.blocks.fill(state(1));
        new.blocks.fill_set(&own, state(2));
        let change = Change {
            old: &old,
            new: &new,
        };
        recorder.record(chunk, &[change]).expect("room on the disk");
    }
    let summary = Summary {
        end: End::Done,
        changed: 125,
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
    reason = "a benchmark may stop and talk"
)]
fn ledger(c: &mut Criterion) {
    let tables = Tables {
        states: Arc::new(states()),
        biomes: Arc::new(BiomeTable::new(["minecraft:plains"])),
        upgrade: None,
    };
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ledger");
    if path.exists() {
        std::fs::remove_dir_all(&path).expect("a folder of this benchmark");
    }
    let ledger = open(&path);
    ledger.tidy().expect("a folder");
    let start = Instant::now();
    thread::scope(|scope| {
        for player in 0..PLAYERS {
            let (ledger, tables) = (&ledger, &tables);
            scope.spawn(move || {
                let history = History::open_in(ledger, &player.to_string()).expect("a folder");
                let mut rng = Rng::new(u64::from(player));
                for number in 0..EDITS / PLAYERS {
                    let mut along = || i32::try_from(rng.below(WIDTH)).unwrap_or_default();
                    let at = BlockPos::new(along(), 64, along());
                    edit(&history, tables, u128::from(number * PLAYERS + player), at);
                }
            });
        }
    });
    eprintln!("{EDITS} edits written in {:?}", start.elapsed());

    let mut group = c.benchmark_group("ledger");
    group
        .sample_size(10)
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(2));
    let middle = BlockPos::new(560, 66, 560);
    group.bench_function("inspect", |b| {
        b.iter(|| {
            let place = (WORLD.to_owned(), middle);
            let mut asked = Inspection::new(open(&path), tables.clone(), place, (0, 10));
            while asked.step().expect("a history").is_none() {}
        });
    });
    let world = SimWorld::new(0..=15, StateId::new(0).expect("air"), SimClock::default());
    for radius in [20, 100] {
        group.bench_function(format!("find_for_rollback_{radius}"), |b| {
            b.iter(|| {
                let area = BlockBox::new(middle, middle).grown(radius);
                let whose = Whose::Session("3".to_owned());
                let place = (WORLD.to_owned(), area, 0);
                let mut rollback = Rollback::new(open(&path), tables.clone(), whose, place, |_| {
                    Ok(std::collections::HashSet::new())
                });
                while matches!(rollback.step(&[], &world), SearchStep::Again) {}
            });
        });
    }
    let start = Instant::now();
    let anew = open(&path);
    while !anew.import().expect("a folder") {}
    eprintln!("read anew from the files in {:?}", start.elapsed());

    let small = path.join("small");
    for (name, history) in [
        ("without", History::open(Folder::new(&small))),
        ("with", History::open_in(&ledger, "9")),
    ] {
        let history = history.expect("a folder");
        let mut id = u128::from(EDITS);
        group.bench_function(format!("small_edit_{name}_list"), |b| {
            b.iter(|| {
                id += 1;
                edit(&history, &tables, id, middle);
            });
        });
    }
    group.finish();
    std::fs::remove_dir_all(&path).expect("a folder of this benchmark");
}

criterion_group!(benches, ledger);
criterion_main!(benches);
