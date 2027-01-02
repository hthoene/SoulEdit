//! Deleting and bringing back on a server that only knows which chunks there are.

use std::cell::{Cell, RefCell};
use std::pin::pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use souledit_core::common::pos::BlockPos;
use soulkit::testing::folder;

use super::*;
use crate::testing::english;

const WORLD: &str = "minecraft:overworld";

/// A world, the kept chunks of deletions, and what stays there.
struct World {
    chunks: RefCell<HashSet<ChunkPos>>,
    kept: RefCell<BTreeMap<String, HashSet<ChunkPos>>>,
    stays: RefCell<Vec<(ChunkPos, Stays)>>,
    busy: Vec<ChunkPos>,
    protected: Vec<ChunkPos>,
    places: Places,
    /// How many homes are named at once.
    named: usize,
    fails: Cell<bool>,
    now_ms: Cell<u64>,
    is_reserved: Rc<Cell<bool>>,
}

struct Reserved(Rc<Cell<bool>>);

impl Drop for Reserved {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

fn at(x: i32, z: i32) -> ChunkPos {
    ChunkPos::new(x, z)
}

impl World {
    fn new() -> Self {
        let chunks = (-1..5).flat_map(|x| (0..2).map(move |z| at(x, z)));
        Self {
            chunks: RefCell::new(chunks.collect()),
            kept: RefCell::default(),
            stays: RefCell::default(),
            busy: Vec::new(),
            protected: Vec::new(),
            places: Places::default(),
            named: usize::MAX,
            fails: Cell::new(false),
            now_ms: Cell::new(1_000),
            is_reserved: Rc::default(),
        }
    }
}

#[allow(clippy::unused_async_trait_impl, reason = "nothing here has to wait")]
impl Ground for &World {
    type Reserved = Reserved;

    fn now_ms(&self) -> u64 {
        self.now_ms.get()
    }
    fn free_mb(&self) -> Result<u64, Refusal> {
        Ok(2_000)
    }
    async fn places(&self, around: Rectangle, reach: Reach) -> Result<Places, Refusal> {
        let Rectangle { low, high } = around;
        let mut places = self.places.clone();
        for (places, reach) in [
            (&mut places.spawns, reach.spawn.max(0)),
            (&mut places.homes, reach.homes.max(0)),
        ] {
            places.retain(|at| {
                (low.x - reach..=high.x + reach).contains(&at.x)
                    && (low.z - reach..=high.z + reach).contains(&at.z)
            });
        }
        if places.homes.len() > self.named {
            return Err(Refusal::Crowded);
        }
        Ok(places)
    }
    async fn unsaved_ms(&self, chunks: &[ChunkPos]) -> Result<Vec<Option<u64>>, Refusal> {
        let age = |chunk: &ChunkPos| u64::try_from(chunk.x * 10).ok();
        Ok(chunks.iter().map(age).collect())
    }
    fn may_edit(&self, chunk: ChunkPos) -> bool {
        !self.protected.contains(&chunk)
    }
    async fn reserve(&self, mut chunks: Vec<ChunkPos>) -> Option<(Reserved, Vec<ChunkPos>)> {
        assert!(!self.is_reserved.replace(true));
        chunks.retain(|chunk| !self.busy.contains(chunk));
        Some((Reserved(Rc::clone(&self.is_reserved)), chunks))
    }
    fn create(&self) -> Result<String, Refusal> {
        let run = format!("run-{}", self.now_ms.get());
        self.kept.borrow_mut().insert(run.clone(), HashSet::new());
        Ok(run)
    }
    async fn remove(&self, run: &str, chunks: &[ChunkPos]) -> Result<Vec<Option<Stays>>, Refusal> {
        assert!(self.is_reserved.get());
        let regions: HashSet<_> = chunks.iter().map(|at| (at.x >> 5, at.z >> 5)).collect();
        assert_eq!(regions.len(), 1);
        if self.fails.get() {
            return Err(Refusal::Gone);
        }
        let go = |chunk: &ChunkPos| {
            let mut stays = self.stays.borrow_mut();
            if let Some(place) = stays.iter().position(|(at, _)| at == chunk) {
                let why = stays[place].1;
                if why == Stays::Changed {
                    // Only the first time.
                    stays.remove(place);
                }
                return Some(why);
            }
            if !self.chunks.borrow_mut().remove(chunk) {
                return Some(Stays::Missing);
            }
            self.kept.borrow_mut().get_mut(run).unwrap().insert(*chunk);
            None
        };
        Ok(chunks.iter().map(go).collect())
    }
    async fn leave_missing(
        &self,
        region: [i32; 2],
        chunks: &mut HashSet<ChunkPos>,
    ) -> Result<(), Refusal> {
        assert!(chunks.iter().all(|at| [at.x >> 5, at.z >> 5] == region));
        chunks.retain(|at| !self.chunks.borrow().contains(at));
        Ok(())
    }
    async fn restore(&self, run: &str) -> Result<Restored, Refusal> {
        let mut kept = self.kept.borrow_mut();
        let kept = kept.get_mut(run).unwrap();
        let before = kept.len();
        kept.retain(|&chunk| !self.chunks.borrow_mut().insert(chunk));
        Ok(Restored {
            back: (before - kept.len()) as u64,
            present: kept.len() as u64,
            is_damaged: false,
        })
    }
    fn bytes(&self, run: &str) -> Result<u64, Refusal> {
        Ok((self.kept.borrow()[run].len() as u64) << 20)
    }
    fn discard(&self, run: &str) -> Result<(), Refusal> {
        self.kept.borrow_mut().remove(run).unwrap();
        Ok(())
    }
}

/// What comes of work on a world that lets nobody wait.
fn now<T>(work: impl Future<Output = T>) -> T {
    match pin!(work).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(done) => done,
        Poll::Pending => panic!("it waits"),
    }
}

/// The chunks from one to another in the first row.
fn row(from: i32, to: i32) -> NewDeletion {
    let [a, b] = [from, to].map(|x| BlockPos::new(x * 16, 0, 0));
    NewDeletion {
        world: WORLD.to_owned(),
        shape: Arc::new(BlockBox::new(a, b)),
        unsaved_ms: None,
    }
}

fn records(name: &str) -> Records {
    Records::new(folder(name).join("deleted-chunks.json"))
}

fn texts(lines: &[Message]) -> Vec<String> {
    lines.iter().map(english).collect()
}

fn run(order: &NewDeletion, world: &World, records: &Records, settings: &Settings) -> Vec<String> {
    let work = delete(order, &world, records, &settings.chunks, || false);
    texts(&now(work))
}

fn bring(number: usize, world: &World, records: &Records) -> Vec<String> {
    let order = NewRestoring {
        world: WORLD.to_owned(),
        number,
    };
    texts(&now(restore(&order, &world, records)))
}

#[test]
fn each_chunk_that_stays_is_told_with_its_reason() {
    let mut world = World::new();
    world.places.spawns = vec![at(4, 3)];
    world.places.homes = vec![at(3, 0)];
    world.busy = vec![at(2, 0)];
    world.protected = vec![at(1, 0)];
    let stays = [(at(0, 0), Stays::Changed), (at(-1, 0), Stays::Player)];
    world.stays.replace(stays.into());
    let mut settings = Settings::default();
    settings.chunks.keep_spawn = 3;
    settings.chunks.keep_homes = 0;
    let records = records("deletion-reasons");
    let mut order = row(-1, 0);
    order.shape = Arc::new(BlockBox::new(
        BlockPos::new(-16, 0, 0),
        BlockPos::new(6 * 16, 0, 0),
    ));
    let told = run(&order, &world, &records, &settings);
    // The spawn keeps 1 to 6, so nothing is left for the others.
    assert!(told[0].starts_with("1 chunk deleted"), "{told:?}");
    assert!(told.contains(&"6 stay because they are near the spawn.".to_owned()));
    assert!(told.contains(&"1 stay because a player is there or near.".to_owned()));
    assert_eq!(told.len(), 4, "{told:?}");
    let gone = records.gone(WORLD, 999).unwrap();
    assert_eq!(gone, [at(0, 0)].into());

    settings.chunks.keep_spawn = -1;
    settings.chunks.min_free_mb = 2_000;
    let told = run(&row(1, 5), &world, &records, &settings);
    assert!(told[0].starts_with("1 chunk deleted"), "{told:?}");
    for why in ["an edit", "near beds", "may not edit", "never generated"] {
        assert!(told.iter().any(|line| line.contains(why)), "{told:?}");
    }
    order.unsaved_ms = Some(35);
    let told = run(&order, &world, &records, &settings);
    assert!(
        told.iter().any(|line| line.contains("more recently")),
        "{told:?}"
    );
}

#[test]
fn homes_stay_however_many_there_are() {
    let mut world = World::new();
    let chunks = (0..100).flat_map(|x| (0..100).map(move |z| at(x, z)));
    world.chunks.replace(chunks.collect());
    // The last ones keep chunks though they are outside.
    let homes = (0..=20).flat_map(|x| (0..=20).map(move |z| at(x * 5, z * 5 + 1)));
    world.places.homes = homes.collect();
    world.places.unread_players = 2;
    world.named = 100;
    let mut order = row(0, 0);
    let end = BlockPos::new(99 * 16, 0, 99 * 16);
    order.shape = Arc::new(BlockBox::new(BlockPos::new(0, 0, 0), end));
    let mut settings = Settings::default();
    settings.chunks.keep_homes = 1;
    let records = records("deletion-homes");
    let told = run(&order, &world, &records, &settings);
    assert!(told[1].contains("2 files of players"), "{told:?}");
    assert_eq!(world.chunks.borrow().len(), 10_000);

    world.places.unread_players = 0;
    world.named = 20;
    let told = run(&order, &world, &records, &settings);
    assert!(told[1].contains("too many homes"), "{told:?}");
    assert_eq!(world.chunks.borrow().len(), 10_000);

    world.named = 100;
    let told = run(&order, &world, &records, &settings);
    let near = |chunk: &ChunkPos| {
        let homes = &world.places.homes;
        let mut far = homes
            .iter()
            .map(|at| at.x.abs_diff(chunk.x).max(at.z.abs_diff(chunk.z)));
        far.any(|far| far <= 1)
    };
    let left = world.chunks.borrow();
    assert!(left.iter().all(near), "{told:?}");
    let mut all = (0..100).flat_map(|x| (0..100).map(move |z| at(x, z)));
    assert!(all.all(|chunk| left.contains(&chunk) == near(&chunk)));

    // Without homes nobody asks for the files.
    drop(left);
    world.places.unread_players = 2;
    settings.chunks.keep_homes = -1;
    let told = run(&row(0, 0), &world, &records, &settings);
    assert!(told[0].starts_with("1 chunk deleted"), "{told:?}");
}

#[test]
fn a_deletion_ends_early_without_forgetting_what_is_unclear() {
    let world = World::new();
    let records = records("deletion-ends");
    let mut settings = Settings::default();
    settings.chunks.min_free_mb = 2_001;
    let told = run(&row(0, 1), &world, &records, &settings);
    assert!(told[1].contains("only 2,000 MB"), "{told:?}");
    settings.chunks.min_free_mb = 0;
    let order = row(0, 1);
    let there = &world;
    let work = delete(&order, &there, &records, &settings.chunks, || true);
    let told = texts(&now(work));
    assert_eq!((told.len(), world.chunks.borrow().len()), (2, 12));
    world.fails.set(true);
    let told = run(&row(0, 1), &world, &records, &settings);
    assert!(told[2].contains("last 2 of them"), "{told:?}");
    assert_eq!(records.gone(WORLD, 999).unwrap().len(), 2);
    assert!(!world.is_reserved.get());
}

#[test]
fn chunks_come_back_unless_there_are_new_ones() {
    let world = World::new();
    let records = records("deletion-back");
    let settings = Settings::default();
    assert_eq!(bring(1, &world, &records).len(), 1);
    run(&row(0, 3), &world, &records, &settings);
    assert_eq!(records.gone(WORLD, 999).unwrap().len(), 4);
    // Somebody was there since.
    world.chunks.borrow_mut().insert(at(3, 0));
    world.now_ms.set(2_000);
    let told = bring(1, &world, &records);
    assert_eq!(told[0], "3 chunks brought back.");
    assert!(told[1].contains("then /restorechunks 2 brings"), "{told:?}");
    assert_eq!(records.gone(WORLD, 999).unwrap(), [at(3, 0)].into());
    assert!(bring(2, &world, &records)[0].contains("Only 1"));

    run(&row(3, 3), &world, &records, &settings);
    assert_eq!(bring(2, &world, &records), ["1 chunk brought back."]);
    assert!(records.gone(WORLD, 999).unwrap().is_empty());
    assert_eq!(records.gone(WORLD, 1_500).unwrap().len(), 4);
    assert_eq!(world.kept.borrow().len(), 1);

    let mut world = world;
    world.now_ms.set(3_000);
    run(&row(0, 0), &world, &records, &settings);
    world.protected = vec![at(0, 0)];
    assert!(bring(1, &world, &records)[0].contains("may not edit"));
}

#[test]
fn old_and_large_deletions_are_not_kept() {
    let world = World::new();
    let records = records("deletion-tidy");
    let mut settings = Settings::default();
    for x in 0..4 {
        world.now_ms.set(1_000 + u64::try_from(x).unwrap());
        run(&row(x, x), &world, &records, &settings);
    }
    let kept = |settings: &Settings, now_ms| {
        tidy(&records, settings, now_ms, |_| Some(&world)).unwrap();
        world.kept.borrow().len()
    };
    assert_eq!(kept(&settings, 1_004), 4);
    settings.chunks.restore_mb = 2;
    assert_eq!(kept(&settings, 1_004), 2);
    settings.chunks.restore_mb = 0;
    assert_eq!(kept(&settings, 1_004), 1);
    assert_eq!(records.gone(WORLD, 999).unwrap().len(), 4);
    assert_eq!(kept(&settings, 1_004 + 15 * DAY_MS), 0);
    // Nor does anybody have a history from then.
    assert!(records.gone(WORLD, 999).unwrap().is_empty());
}
