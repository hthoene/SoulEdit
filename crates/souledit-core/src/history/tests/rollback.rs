//! Taking back what one of several players has changed, compared with a slow and obvious way.

use std::collections::BTreeMap;
use std::io;
use std::sync::Mutex;

use super::*;
use crate::history::{Found, Histories, Ledger, Rollback, Whose};
use crate::pattern::Pattern;
use std::sync::atomic::Ordering::Relaxed;

pub const OVERWORLD: &str = "minecraft:overworld";

/// The folders of all sessions.
#[derive(Clone, Debug, Default)]
struct Disks(Arc<Mutex<BTreeMap<String, SimDisk>>>);

impl Histories<SimDisk> for Disks {
    fn names(&self) -> io::Result<Vec<String>> {
        Ok(self.0.lock().unwrap().keys().cloned().collect())
    }

    fn folder(&self, name: &str) -> SimDisk {
        let mut disks = self.0.lock().unwrap();
        disks.entry(name.to_owned()).or_default().clone()
    }
}

/// A world with several players.
pub struct Many {
    pub sim: Sim,
    pub ledger: Arc<Ledger<SimDisk>>,
    /// The folder with the ledger.
    pub log: SimDisk,
    disks: Disks,
    histories: BTreeMap<String, History<SimDisk>>,
    next: u128,
}

/// The session of a player.
fn session(name: &str) -> SessionId {
    SessionId(name.bytes().fold(0, |id, byte| id << 8 | u128::from(byte)))
}

/// Positions with what was there before and after an edit.
type Changes<T> = Vec<(usize, [T; 2])>;

impl Many {
    pub fn new(seed: u64) -> Self {
        let (log, disks) = (SimDisk::default(), Disks::default());
        let ledger = Ledger::new(log.clone(), disks.clone());
        ledger.tidy().unwrap();
        Self {
            sim: Sim::new(seed),
            ledger,
            log,
            disks,
            histories: BTreeMap::new(),
            next: 1,
        }
    }

    pub fn disk(&self, name: &str) -> SimDisk {
        self.disks.folder(name)
    }

    fn history(&mut self, name: &str) -> History<SimDisk> {
        let open = || History::open_in(&self.ledger, name).unwrap();
        let known = self.histories.entry(name.to_owned());
        known.or_insert_with(open).clone()
    }

    /// Goes on as after a new start of the server.
    pub fn restart(&mut self) {
        self.histories.clear();
        for disk in self.disks.0.lock().unwrap().values_mut() {
            *disk = disk.restarted(false);
        }
        self.log = self.log.restarted(false);
        self.ledger = Ledger::new(self.log.clone(), self.disks.clone());
        self.ledger.tidy().unwrap();
    }

    /// Orders an edit of a player.
    fn order(&mut self, name: &str, operation: Operation, urgency: Urgency) {
        self.sim.now_ms += 1_000;
        let info = EditInfo {
            time_ms: self.sim.now_ms,
            ..info(self.next, operation.bounds())
        };
        self.next += 1;
        let recorder = self
            .history(name)
            .recorder(info, self.sim.tables.clone(), self.sim.limits);
        self.sim.engine.submit(Edit {
            session: session(name),
            urgency,
            operation,
            entities: None,
            limit: None,
            generate: true,
            allowed: None,
            forbidden: None,
            breaker: None,
            payment: None,
            recorder: Some(Box::new(recorder)),
            updates: None,
        });
    }

    fn run(&mut self, name: &str, operation: Operation) {
        self.order(name, operation, Urgency::Bulk);
        assert_eq!(self.sim.finish().end, End::Done);
    }

    fn scatter(&self, bounds: BlockBox, seed: u64) -> Operation {
        self.sim.scatter(bounds, seed).0
    }

    pub fn fill(&mut self, name: &str, bounds: BlockBox, block: &str) {
        let pattern: Box<dyn Pattern> = Box::new(Single(self.sim.id(block)));
        let fill = crate::op::Fill {
            shape: Arc::new(bounds),
            mask: None,
            pattern,
            shared: Arc::default(),
        };
        self.run(name, Operation::Block(Box::new(fill)));
    }

    pub fn replay(&mut self, name: &str, direction: Direction) -> bool {
        self.sim.history = self.history(name);
        self.sim.done(direction)
    }

    fn rollback(&self, whose: Whose, bounds: BlockBox, since_ms: u64) -> (Operation, Arc<Found>) {
        let rollback = Rollback::new(
            Arc::clone(&self.ledger),
            self.sim.tables.clone(),
            whose,
            (OVERWORLD.to_owned(), bounds, since_ms),
            |_| Ok(HashSet::new()),
        );
        let found = rollback.found();
        (Operation::Search(Box::new(rollback)), found)
    }

    /// What `mod` takes back.
    fn take_back(&mut self, whose: &str, bounds: BlockBox, since_ms: u64) -> Arc<Found> {
        let whose = match whose {
            "*" => Whose::Everybody,
            name => Whose::Session(name.to_owned()),
        };
        let (operation, found) = self.rollback(whose, bounds, since_ms);
        self.run("mod", operation);
        found
    }
}

fn everywhere() -> BlockBox {
    area([0, 0, 0], [31, 31, 31])
}

/// An edit as the slow way keeps it.
struct Made {
    whose: &'static str,
    time_ms: u64,
    known: Known,
    is_undone: bool,
}

/// What the world becomes, position by position.
fn obvious<T: Clone + PartialEq>(
    world: &mut [T],
    made: &[(bool, Changes<T>)],
    inside: impl Fn(usize) -> bool,
) -> u64 {
    let mut stays = 0;
    let maps: Vec<BTreeMap<usize, &[T; 2]>> = made
        .iter()
        .map(|(_, known)| known.iter().map(|(at, sides)| (*at, sides)).collect())
        .collect();
    for (at, block) in world.iter_mut().enumerate().filter(|(at, _)| inside(*at)) {
        let (mut is_back, mut is_meant) = (false, false);
        let mut is_open = true;
        for ((is_ours, _), known) in made.iter().zip(&maps).rev() {
            let Some([old, new]) = known.get(&at) else {
                continue;
            };
            is_meant |= is_ours;
            is_open &= *is_ours && block == new;
            if is_open {
                *block = old.clone();
                is_back = true;
            }
        }
        stays += u64::from(is_meant && !is_back);
    }
    stays
}

fn sides(made: &Made) -> (Changes<Cell>, Changes<BiomeId>) {
    (made.known.blocks.clone(), made.known.biomes.clone())
}

#[test]
fn a_rollback_equals_the_obvious_way_whatever_others_have_done() {
    side_by_side(0..12, |seed| {
        let mut rng = Rng::new(seed);
        let mut many = Many::new(seed);
        let mut made: Vec<Made> = Vec::new();
        let corner = |rng: &mut Rng| [31, 31, 31].map(|end| rng.below(end + 1).cast_signed());
        for step in 0..30 {
            let case = format!("seed {seed}, step {step}");
            let before = cells(&many.sim.world);
            let whose = ["anna", "bert"][rng.below(2) as usize];
            let mut by = whose;
            match rng.below(10) {
                0..5 => {
                    let bounds = area(corner(&mut rng), corner(&mut rng));
                    let scatter = many.scatter(bounds, seed * 100 + step);
                    many.run(whose, scatter);
                }
                5 => {
                    // The last edit of a player, also when others came after it.
                    let last = made.iter().rposition(|m| m.whose == whose && !m.is_undone);
                    assert_eq!(many.replay(whose, Undo), last.is_some(), "{case}");
                    if let Some(last) = last {
                        made[last].is_undone = true;
                    }
                    continue;
                }
                6 => {
                    many.restart();
                    continue;
                }
                7 => {
                    for _ in 0..400 {
                        let [x, y, z] = corner(&mut rng);
                        let cell = match rng.below(3) {
                            0 => (many.sim.id("chest"), Some(data(rng.below(64)))),
                            1 => (many.sim.id("air"), None),
                            _ => (many.sim.id("dirt"), None),
                        };
                        many.sim.put(BlockPos::new(x, y, z), cell);
                    }
                    continue;
                }
                _ => {
                    let bounds = area(corner(&mut rng), corner(&mut rng));
                    let since = rng.below(3) as usize * made.len() / 4;
                    let since = made.get(since).map_or(0, |made| made.time_ms);
                    let whose = ["anna", "bert", "*"][rng.below(3) as usize];
                    let mut expected = before.clone();
                    let known = made
                        .iter()
                        .filter(|made| made.time_ms >= since && !made.is_undone);
                    let (blocks, biomes): (Vec<_>, Vec<_>) = known
                        .map(|made| {
                            let is_ours = whose == "*" || made.whose == whose;
                            let (blocks, biomes) = sides(made);
                            ((is_ours, blocks), (is_ours, biomes))
                        })
                        .unzip();
                    let places: HashSet<_> = all_blocks()
                        .filter(|&at| bounds.contains(at))
                        .map(number)
                        .collect();
                    let inside = |at: usize| places.contains(&at);
                    let stays = obvious(&mut expected.blocks, &blocks, inside);
                    obvious(&mut expected.biomes, &biomes, inside);
                    let found = many.take_back(whose, bounds, since);
                    by = "mod";
                    assert_world(&many.sim, &expected, &case);
                    assert_eq!(found.stays.load(Relaxed), stays, "{case}");
                    assert_eq!(found.unreadable.load(Relaxed), 0);
                }
            }
            let now = cells(&many.sim.world);
            let known = Known {
                blocks: differences(&before.blocks, &now.blocks),
                biomes: differences(&before.biomes, &now.biomes),
            };
            if known.blocks.is_empty() && known.biomes.is_empty() {
                continue;
            }
            made.push(Made {
                whose: by,
                time_ms: many.sim.now_ms,
                known,
                is_undone: false,
            });
        }
    });
}

#[test]
fn a_rollback_can_be_undone_and_repeated() {
    let mut many = Many::new(4);
    let scatter = many.scatter(everywhere(), 2);
    many.run("anna", scatter);
    many.fill("bert", area([4, 4, 4], [20, 20, 20]), "glass");
    let scatter = many.scatter(area([10, 0, 0], [31, 31, 31]), 4);
    many.run("anna", scatter);
    let before = cells(&many.sim.world);
    let found = many.take_back("anna", everywhere(), 0);
    assert_eq!(found.edits.load(Relaxed), 2);
    let after = cells(&many.sim.world);
    assert!(before != after);
    assert!(many.replay("mod", Undo));
    assert_world(&many.sim, &before, "undone");
    assert!(many.replay("mod", Redo));
    assert_world(&many.sim, &after, "repeated");
    // Nothing is left to be taken back a second time.
    many.take_back("anna", everywhere(), 0);
    assert_world(&many.sim, &after, "twice");
}

#[test]
fn a_chest_that_was_emptied_since_is_not_filled_again() {
    let mut many = Many::new(5);
    let at = BlockPos::new(3, 3, 3);
    let one = BlockBox::new(at, at);
    let (chest, stone) = (many.sim.id("chest"), many.sim.id("stone"));
    let now = |many: &Many| cells(&many.sim.world).blocks[number(at)].clone();
    many.sim.put(at, (chest, Some(data(5))));
    many.fill("anna", one, "stone");
    many.take_back("anna", everywhere(), 0);
    assert_eq!(now(&many), (chest, Some(data(5))));
    // Somebody takes the items and puts the stone back. The rollback has the last word there, so
    // the edit before it does not count any more.
    many.sim.put(at, (stone, None));
    many.take_back("anna", everywhere(), 0);
    assert_eq!(now(&many), (stone, None));

    // A chest that an edit has filled, and somebody else after it.
    many.sim.put(at, (chest, None));
    let put = many.scatter(everywhere(), 7);
    many.run("bert", put);
    let places = all_blocks().filter(|&at| cells(&many.sim.world).blocks[number(at)].1.is_some());
    let filled = places.take(2).collect::<Vec<_>>();
    many.sim.put(filled[0], (chest, Some(data(900))));
    let left = cells(&many.sim.world).blocks[number(filled[0])].clone();
    many.take_back("bert", everywhere(), 0);
    let after = cells(&many.sim.world);
    assert_eq!(after.blocks[number(filled[0])], left);
    assert_eq!(after.blocks[number(filled[1])].1, None);
}

#[test]
fn a_rollback_waits_for_edits_that_run_and_later_ones_wait_for_it() {
    side_by_side(0..12, |slices| {
        let mut many = Many::new(slices);
        many.sim.world.write_ns = 3_000;
        if slices % 2 == 1 {
            // The rollback has to read the list anew, and must not forget what ran at once.
            many.log.remove("edits.log").unwrap();
        }
        let start = cells(&many.sim.world);
        let (huge, small) = (everywhere(), area([9, 9, 9], [25, 25, 25]));
        let scatter = many.scatter(huge, 2);
        many.order("anna", scatter, Urgency::Bulk);
        for _ in 0..slices {
            many.sim.engine.slice(&mut many.sim.world, 30_000_000);
            many.sim.executor.run_all();
        }
        // Some chunks get the brush before the huge edit, others after it.
        let scatter = many.scatter(small, 3);
        many.order("bert", scatter, Urgency::Interactive);
        many.sim.engine.read_interactive(&mut many.sim.world);
        let (operation, found) = many.rollback(Whose::Everybody, everywhere(), 0);
        many.order("mod", operation, Urgency::Bulk);
        let fill = many.scatter(area([0, 0, 0], [15, 3, 15]), 5);
        many.order("cleo", fill, Urgency::Bulk);
        while !many.sim.engine.is_idle() {
            many.sim.engine.slice(&mut many.sim.world, 30_000_000);
            many.sim.executor.run_all();
        }
        many.sim.engine.take_finished();
        let case = format!("after {slices} slices");
        assert_eq!(found.edits.load(Relaxed), 2, "{case}");
        assert!(many.replay("cleo", Undo));
        assert_world(&many.sim, &start, &case);
        assert_eq!(found.stays.load(Relaxed), 0, "{case}");
    });
}

#[test]
fn edits_that_did_not_come_to_their_end_are_taken_back_as_far_as_they_came() {
    for crash in [false, true] {
        let mut many = Many::new(6);
        many.fill("anna", area([0, 0, 0], [31, 9, 31]), "dirt");
        let start = cells(&many.sim.world);
        many.fill("anna", everywhere(), "sand");
        let filled = cells(&many.sim.world);
        // An undo ends in the middle, by itself or with the server.
        let replay = many.history("anna").replay(Undo, &many.sim.tables);
        let replay = replay.unwrap().unwrap();
        many.sim.world.write_ns = 3_000;
        many.sim.submit(replay.operation, replay.recorder);
        while cells(&many.sim.world) == filled {
            many.sim.engine.slice(&mut many.sim.world, 30_000_000);
            many.sim.executor.run_all();
        }
        assert!(cells(&many.sim.world) != start);
        if crash {
            let world = many.sim.world.clone();
            many.sim = Sim::new(7);
            many.sim.world = world;
            many.sim.now_ms = 10_000;
            many.restart();
        } else {
            many.sim.engine.cancel(SessionId(1));
            assert_eq!(many.sim.finish().end, End::Cancelled);
        }
        // Both edits go everywhere, also where the later one is undone already.
        many.take_back("anna", everywhere(), 0);
        let stone = many.sim.id("stone");
        let now = cells(&many.sim.world);
        assert!(now.blocks.iter().all(|cell| *cell == (stone, None)));
    }
}

#[test]
fn a_damaged_or_missing_file_leaves_its_blocks_alone() {
    let mut many = Many::new(8);
    many.fill("anna", area([0, 0, 0], [31, 9, 31]), "dirt");
    let below = cells(&many.sim.world);
    many.fill("anna", area([0, 5, 0], [31, 15, 31]), "sand");
    let before = cells(&many.sim.world);
    let disk = many.disk("anna");
    let mut content = disk.content("000002.seh").unwrap();
    // In a record that the search passes over.
    let at = content.len() / 2;
    content[at] ^= 1;
    disk.set_content("000002.seh", content);
    let found = many.take_back("anna", everywhere(), 0);
    assert_eq!(found.unreadable.load(Relaxed), 1);
    let now = cells(&many.sim.world);
    let stone = (many.sim.id("stone"), None);
    for at in all_blocks() {
        let place = number(at);
        let is_known = [&below, &before].map(|cells| cells.blocks[place] == now.blocks[place]);
        assert!(
            now.blocks[place] == stone || is_known[0] || is_known[1],
            "{at:?}"
        );
        assert!(at.y >= 5 || now.blocks[place] == stone, "{at:?}");
    }
    assert!(many.replay("mod", Undo));
    assert_world(&many.sim, &before, "undone");
    disk.remove("000002.seh").unwrap();
    let found = many.take_back("anna", everywhere(), 0);
    assert_eq!(found.edits.load(Relaxed), 1);
}

#[test]
fn more_edits_than_open_files_are_taken_back() {
    let mut many = Many::new(9);
    let start = cells(&many.sim.world);
    for seed in 0..150 {
        let x = i32::try_from(seed % 20).unwrap();
        let scatter = many.scatter(area([x, 0, 0], [x + 11, 9, 31]), seed);
        many.run("anna", scatter);
    }
    let found = many.take_back("anna", everywhere(), 0);
    assert_eq!(found.stays.load(Relaxed), 0);
    assert_world(&many.sim, &start, "all of them");
}

#[test]
fn chunks_that_were_deleted_since_are_left_out() {
    let mut many = Many::new(10);
    many.fill("anna", everywhere(), "sand");
    let rollback = Rollback::new(
        Arc::clone(&many.ledger),
        many.sim.tables.clone(),
        Whose::Everybody,
        (OVERWORLD.to_owned(), everywhere(), 0),
        |_| Ok(HashSet::from([ChunkPos::new(0, 0)])),
    );
    many.run("mod", Operation::Search(Box::new(rollback)));
    let now = cells(&many.sim.world);
    for at in all_blocks() {
        let is_gone = at.x < 16 && at.z < 16;
        let block = if is_gone { "sand" } else { "stone" };
        assert_eq!(now.blocks[number(at)].0, many.sim.id(block), "{at:?}");
    }
}
