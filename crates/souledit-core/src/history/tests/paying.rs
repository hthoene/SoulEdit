//! Edits that pay for their blocks. Whatever happens, no item and no content of a chest may be
//! there twice: in the inventory and as a block of the world.

use std::collections::BTreeMap;
use std::sync::Mutex;

use super::*;
use crate::engine::{Answer, Charge, Forbidden, Items, Lack, Payment, Purse, Terms};
use crate::history::{Gains, Paid, Payer, Settlement};
use crate::op::Within;
use crate::prices::{Price, Prices};

const PLAYER: u128 = 7;
const FREE: [&str; 1] = ["water"];
const PLACED: [&str; 14] = [
    "stone",
    "dirt",
    "sand",
    "oak_log",
    "chest[facing=north,type=single]",
    "oak_stairs",
    "white_wool",
    "red_wool",
    "snow[layers=1]",
    "glass",
    "spruce_log",
    "poppy",
    "copper_chest",
    "exposed_copper_chest",
];

type Counts = BTreeMap<Arc<str>, u64>;

/// The inventory of a player who answers when the test wants it.
#[derive(Clone, Debug, Default)]
struct Bag(Arc<Mutex<Content>>);

#[derive(Debug, Default)]
struct Content {
    items: Counts,
    questions: Vec<(u32, Items, Answer)>,
    /// How many edits have asked so far.
    edits: u32,
    settled: u32,
}

#[derive(Debug)]
struct BagOf {
    bag: Bag,
    prices: Arc<Prices>,
    number: u32,
}

impl Bag {
    fn purse(&self, prices: &Arc<Prices>) -> Box<dyn Purse> {
        let mut content = self.0.lock().unwrap();
        content.edits += 1;
        Box::new(BagOf {
            bag: self.clone(),
            prices: Arc::clone(prices),
            number: content.edits,
        })
    }

    fn give(&self, name: &str, count: u64) {
        *self.0.lock().unwrap().items.entry(name.into()).or_default() += count;
    }

    fn take(&self, name: &str) -> bool {
        let mut content = self.0.lock().unwrap();
        let left = content.items.get_mut(name).filter(|left| **left > 0);
        left.map(|left| *left -= 1).is_some()
    }

    /// Takes the items for the oldest question.
    fn answer(&self, prices: &Prices) {
        let mut content = self.0.lock().unwrap();
        if content.questions.is_empty() {
            return;
        }
        let (_, wanted, answer) = content.questions.remove(0);
        let mut taken = Items::new();
        for (item, count) in wanted {
            let left = content
                .items
                .entry(Arc::clone(prices.name(item)))
                .or_default();
            let part = count.min(*left);
            *left -= part;
            taken.push((item, part));
        }
        drop(content);
        answer.taken(taken);
    }
}

impl Purse for BagOf {
    fn ask(&mut self, wanted: &Items, answer: Answer) {
        let question = (self.number, wanted.clone(), answer);
        self.bag.0.lock().unwrap().questions.push(question);
    }

    fn revoke(&mut self) {
        let questions = &mut self.bag.0.lock().unwrap().questions;
        questions.retain(|(number, ..)| *number != self.number);
    }

    fn settle(self: Box<Self>, back: Items, earned: Items) {
        self.bag.0.lock().unwrap().settled += 1;
        for (item, count) in back.into_iter().chain(earned) {
            self.bag.give(self.prices.name(item), count);
        }
    }
}

fn fill(bounds: BlockBox, state: StateId) -> Operation {
    Operation::Block(Box::new(crate::op::Fill {
        shape: Arc::new(bounds),
        mask: None,
        pattern: Box::new(Single(state)),
        shared: Arc::default(),
    }))
}

struct Shop {
    sim: Sim,
    bag: Bag,
    prices: Arc<Prices>,
    gives_back: bool,
}

/// Leaves out some blocks, each time others.
#[derive(Debug)]
struct Patchy(u64);

impl Allowed for Patchy {
    fn retain(&self, at: SectionPos, set: &mut BlockSet) {
        for block in set.clone().iter() {
            if hash(self.0, at.block(block)).below(5) == 0 {
                set.remove(block);
            }
        }
    }
}

impl Shop {
    fn new(seed: u64) -> Self {
        let sim = Sim::new(seed);
        let items = PLACED.map(|name| (name.split('[').next().unwrap(), sim.id(name)));
        let free = FREE.map(str::to_owned);
        let prices = Prices::new(&sim.tables.states, items, &free, &[]);
        Self {
            sim,
            bag: Bag::default(),
            prices: Arc::new(prices),
            gives_back: false,
        }
    }

    fn submit(&mut self, mut edit: Edit, settlement: Option<Settlement>) {
        edit.payment = settlement.map(|all| Payment {
            purse: self.bag.purse(&all.terms.prices),
            terms: all.terms,
        });
        self.sim.engine.submit(edit);
    }

    fn edit(operation: Operation, recorder: Box<dyn Recorder>) -> Edit {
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
            recorder: Some(recorder),
            updates: None,
        }
    }

    fn payer(&self) -> Payer {
        Payer {
            player: PLAYER,
            prices: Arc::clone(&self.prices),
            earns: self.gives_back,
        }
    }

    /// An edit of the player with these blocks.
    fn place(&self, operation: Operation, gains: Gains) -> (Edit, Settlement) {
        let info = info(1, area([0; 3], [31; 3]));
        let (tables, limits) = (self.sim.tables.clone(), self.sim.limits);
        let recorder = self.sim.history.recorder(info, tables, limits);
        let recorder = recorder.paid(Some(Paid {
            payer: PLAYER,
            charges: true,
            gains,
            free: self.prices.free().to_vec(),
        }));
        let terms = Terms {
            prices: Arc::clone(&self.prices),
            charge: Charge::Everything,
            earns: gains == Gains::Given,
            keeps_data: false,
        };
        let edit = Self::edit(operation, Box::new(recorder));
        let earner = PLAYER;
        (edit, Settlement { terms, earner })
    }

    fn set(&mut self, bounds: BlockBox, name: &str) {
        let operation = fill(bounds, self.sim.id(name));
        let gains = self.gains();
        let (edit, settlement) = self.place(operation, gains);
        self.submit(edit, Some(settlement));
    }

    const fn gains(&self) -> Gains {
        if self.gives_back {
            Gains::Given
        } else {
            Gains::Nothing
        }
    }

    /// The edit of an undo or redo and how it is paid, `None` if there is nothing to do.
    fn replay(&self, direction: Direction, pays: bool) -> Option<(Edit, Option<Settlement>)> {
        let replay = self
            .sim
            .history
            .replay(direction, &self.sim.tables)
            .unwrap()?;
        let now = pays.then(|| self.payer());
        let priced = |free: &[String]| {
            assert_eq!(free, self.prices.free());
            Arc::clone(&self.prices)
        };
        let settlement = replay.settle(now, priced).unwrap();
        let edit = Edit {
            entities: replay.entities,
            ..Self::edit(replay.operation, replay.recorder)
        };
        Some((edit, settlement))
    }

    #[track_caller]
    fn done(&mut self, direction: Direction) -> Summary {
        let (edit, settlement) = self.replay(direction, true).unwrap();
        self.submit(edit, settlement);
        self.finish()
    }

    /// A little of the edits' work. `chance` decides whether the inventory answers.
    fn step(&mut self, chance: bool) -> Option<Summary> {
        self.sim.engine.slice(&mut self.sim.world, 200_000);
        self.sim.executor.run_one();
        if chance {
            self.bag.answer(&self.prices);
        }
        let finished = self.sim.engine.take_finished().pop();
        finished.map(|finished| finished.summary)
    }

    #[track_caller]
    fn finish(&mut self) -> Summary {
        for _ in 0..100_000 {
            if let Some(summary) = self.step(true) {
                assert!(self.bag.0.lock().unwrap().questions.is_empty());
                return summary;
            }
        }
        panic!("the edit does not come to an end");
    }

    /// All items, those in blocks of the world included.
    fn wealth(&self) -> Counts {
        let mut all = self.bag.0.lock().unwrap().items.clone();
        for at in all_sections() {
            let content = self.sim.world.section(at).unwrap();
            for state in BlockIndex::all().map(|block| content.blocks.get(block)) {
                if let Price::Items(item, count) = self.prices.of(state) {
                    let name = self.prices.name(item);
                    *all.entry(Arc::clone(name)).or_default() += u64::from(count);
                }
            }
        }
        all.retain(|_, count| *count > 0);
        all
    }

    /// The contents of all chests, those that were taken out included.
    fn contents(&self, taken: &[EncodedCompound]) -> Vec<EncodedCompound> {
        let mut all = taken.to_vec();
        for at in all_sections() {
            let content = self.sim.world.section(at).unwrap();
            all.extend(content.block_entities.iter().map(|e| e.data.clone()));
        }
        all
    }

    /// The player mines or places blocks by hand.
    fn play(&mut self, rng: &mut Rng, taken: &mut Vec<EncodedCompound>) {
        for _ in 0..rng.below(60) {
            let [x, y, z] = [0; 3].map(|_| i32::try_from(rng.below(12)).unwrap());
            let at = BlockPos::new(x, y, z);
            let content = self.sim.world.section(at.section()).unwrap();
            let state = content.blocks.get(at.index());
            let entity = content
                .block_entities
                .iter()
                .find(|e| e.block == at.index());
            if let Some(entity) = entity {
                taken.push(entity.data.clone());
                if rng.below(2) == 0 {
                    // Only what is in it.
                    self.sim.world.set_state(at, state);
                    continue;
                }
            } else if self
                .sim
                .tables
                .states
                .with_fact(Fact::BlockEntity)
                .contains(state)
                && rng.below(2) == 0
                && let Some(data) = taken.pop()
            {
                let block = at.index();
                self.sim
                    .world
                    .set_block_entity(at, BlockEntity { block, data });
                continue;
            }
            if let Price::Items(item, count) = self.prices.of(state) {
                self.bag.give(self.prices.name(item), count.into());
            }
            let name = PLACED[rng.below(14) as usize];
            let is_placed = rng.below(3) == 0 && self.bag.take(name.split('[').next().unwrap());
            let new = if is_placed { name } else { "air" };
            self.sim.world.set_state(at, self.sim.id(new));
        }
    }
}

fn random_operation(shop: &Shop, rng: &mut Rng, seed: u64) -> Operation {
    let mut edge = || i32::try_from(rng.below(12)).unwrap();
    let bounds = area([edge(), edge(), edge()], [edge(), edge(), edge()]);
    let few = |rng: &mut Rng| {
        let names = [
            "air",
            "stone",
            "dirt",
            "sand",
            "oak_log[axis=x]",
            "chest[facing=south,type=left]",
            "snow[layers=5]",
            "snow[layers=2]",
            "water",
            "spawner",
            "oak_stairs[half=top]",
            "glass",
            "chest[facing=east]",
            "copper_chest",
            "exposed_copper_chest",
        ];
        shop.sim.id(names[rng.below(15) as usize])
    };
    if rng.below(2) == 0 {
        let to = few(rng);
        return fill(bounds, to);
    }
    Operation::Block(Box::new(Scatter {
        bounds,
        seed,
        to: (0..4).map(|_| few(rng)).collect(),
        chest: shop.sim.id("chest"),
    }))
}

/// The world to begin with: some of everything, chests with contents that are there once.
fn furnish(shop: &mut Shop, rng: &mut Rng) {
    for number in 0..600 {
        let [x, y, z] = [0; 3].map(|_| i32::try_from(rng.below(12)).unwrap());
        let at = BlockPos::new(x, y, z);
        let name = PLACED[rng.below(14) as usize];
        shop.sim.world.set_state(at, shop.sim.id(name));
        if name.contains("chest") {
            let (block, data) = (at.index(), data(100 + number));
            shop.sim
                .world
                .set_block_entity(at, BlockEntity { block, data });
        }
    }
    for name in PLACED {
        shop.bag
            .give(name.split('[').next().unwrap(), rng.below(400).into());
    }
}

fn nothing_is_doubled(seed: u64) {
    let mut rng = Rng::new(seed);
    let mut shop = Shop::new(seed);
    furnish(&mut shop, &mut rng);
    let start = shop.wealth();
    let mut taken = Vec::new();
    for step in 0..40 {
        // Who gets items and takes the edit back without paying has both. Only somebody who need not
        // pay can do that.
        let gives_back = seed.is_multiple_of(2);
        shop.gives_back = gives_back && rng.below(2) == 0;
        let next = match rng.below(6) {
            0..2 => {
                let operation = random_operation(&shop, &mut rng, seed * 100 + step);
                let gains = shop.gains();
                let (edit, settlement) = shop.place(operation, gains);
                Some((edit, Some(settlement)))
            }
            2..5 => shop.replay(Undo, gives_back || rng.below(8) > 0),
            _ => shop.replay(Redo, true),
        };
        let what = next.as_ref().map(|(edit, settlement)| {
            let kind = format!("{:?}", edit.operation);
            let terms = settlement
                .as_ref()
                .map(|all| (all.terms.charge, all.terms.earns));
            let direction = kind
                .find("direction: ")
                .map(|at| kind[at..at + 60].to_owned());
            format!("{direction:?} {terms:?}")
        });
        if let Some((mut edit, settlement)) = next {
            if rng.below(4) == 0 {
                edit.allowed = Some(Box::new(Patchy(rng.below(1000).into())));
            }
            if rng.below(4) == 0 && !what.as_ref().unwrap().contains("Undo") {
                let states = Arc::clone(&shop.sim.tables.states);
                let forbidden = ["sand", "chest", "air"].map(|name| states.parse(name).unwrap());
                edit.forbidden = Forbidden::new(forbidden.into_iter().collect(), states);
            }
            if rng.below(6) == 0 && matches!(edit.operation, Operation::Block(_)) {
                edit.limit = Some(rng.below(1000).into());
            }
            shop.submit(edit, settlement);
            let cancel = (rng.below(3) == 0).then(|| rng.below(60));
            let interferes = rng.below(3) == 0;
            for at in 0.. {
                if cancel == Some(at) {
                    shop.sim.engine.cancel(SessionId(1));
                }
                let chance = rng.below(4) == 0;
                if shop.step(chance).is_some() {
                    break;
                }
                if interferes && rng.below(5) == 0 {
                    shop.play(&mut rng, &mut taken);
                }
                assert!(at < 100_000, "no end");
            }
        }
        if rng.below(2) == 0 {
            shop.play(&mut rng, &mut taken);
        }
        if rng.below(10) == 0 {
            shop.sim.restart(false);
        }
        for (name, count) in shop.wealth() {
            let most = start.get(&name).copied().unwrap_or(0);
            assert!(
                count <= most,
                "seed {seed}, step {step}: {count} of {most} {name}, {what:?}"
            );
        }
        let mut contents = shop.contents(&taken);
        let count = contents.len();
        contents.sort_by_key(|data| format!("{data:?}"));
        contents.dedup();
        assert_eq!(contents.len(), count, "seed {seed}, step {step}: {what:?}");
    }
}

#[test]
fn no_item_and_no_content_is_ever_there_twice() {
    side_by_side(0..160, nothing_is_doubled);
}

/// The world is air and the player has stone, so all of it is there after every step.
fn stone_shop(count: u64) -> Shop {
    let mut shop = Shop::new(3);
    let air = shop.sim.id("air");
    for at in all_blocks() {
        shop.sim.world.set_state(at, air);
    }
    shop.bag.give("stone", count);
    shop
}

#[test]
fn whatever_ends_an_edit_the_rest_of_the_items_comes_back() {
    let bounds = area([0; 3], [31, 15, 31]);
    for ends_after in (0..80).step_by(3) {
        for way in 0..4 {
            let case = format!("way {way} after {ends_after}");
            let mut shop = stone_shop(10_000);
            let start = shop.wealth();
            let world = cells(&shop.sim.world);
            shop.set(bounds, "stone");
            let mut summary = None;
            for at in 0..ends_after {
                // Now and then the inventory lets it wait.
                summary = summary.or(shop.step(at % 7 == 0));
            }
            match way {
                0 => shop.sim.engine.cancel(SessionId(1)),
                1 => shop.sim.engine.end_all(&End::Stopped),
                2 => shop.sim.world.set_loaded(ChunkPos::new(1, 1), false),
                _ => {}
            }
            let summary = summary.unwrap_or_else(|| shop.finish());
            assert_eq!(shop.wealth(), start, "{case}");
            if way == 3 {
                assert_eq!(summary.end, End::Done);
                let missing = &summary.unpaid[0];
                assert_eq!((&*missing.name, missing.count), ("stone", 6384));
                assert_eq!(summary.changed, 10_000);
            }
            shop.sim.world.set_loaded(ChunkPos::new(1, 1), true);
            if shop.replay(Undo, true).is_none() {
                assert!(cells(&shop.sim.world) == world, "{case}");
                continue;
            }
            for direction in [Undo, Redo, Undo] {
                // The first one was only asked for above and never ran.
                if shop.sim.history.next(direction).is_none() {
                    continue;
                }
                assert_eq!(shop.done(direction).end, End::Done, "{case}");
                assert_eq!(shop.wealth(), start, "{case}, {direction:?}");
            }
            assert_world(&shop.sim, &world, &case);
            assert_eq!(shop.bag.0.lock().unwrap().items["stone"], 10_000);
        }
    }
}

#[test]
fn two_edits_share_one_inventory() {
    let mut shop = stone_shop(3000);
    let start = shop.wealth();
    for (session, x) in [(1, 0), (2, 16)] {
        let bounds = area([x, 0, 0], [x + 15, 7, 15]);
        let operation = fill(bounds, shop.sim.id("stone"));
        let (edit, settlement) = shop.place(operation, Gains::Nothing);
        let session = SessionId(session);
        shop.submit(Edit { session, ..edit }, Some(settlement));
    }
    let both = [shop.finish(), shop.finish()];
    assert_eq!(both.iter().map(|one| one.changed).sum::<u64>(), 3000);
    let missing = both.iter().flat_map(|one| &one.unpaid);
    assert_eq!(missing.map(|one| one.count).sum::<u64>(), 1096);
    assert_eq!(shop.wealth(), start);
}

#[test]
fn what_dropped_is_paid_when_it_is_put_back() {
    let mut shop = stone_shop(0);
    let at = BlockPos::new(1, 1, 1);
    shop.sim.put(at, (shop.sim.id("chest"), Some(data(3))));
    let operation = fill(BlockBox::new(at, at), shop.sim.id("air"));
    let (edit, settlement) = shop.place(operation, Gains::Dropped);
    shop.submit(edit, Some(settlement));
    shop.finish();
    // Nobody has picked it up.
    assert_eq!(shop.done(Undo).unpaid[0].count, 1);
    shop.done(Redo);
    shop.bag.give("chest", 1);
    assert_eq!(shop.done(Undo).unpaid, []);
    let content = shop.sim.world.section(at.section()).unwrap();
    assert_eq!(content.blocks.get(at.index()), shop.sim.id("chest"));
    assert!(content.block_entities.iter().all(|e| e.data != data(3)));
    assert!(!shop.bag.take("chest"));
}

/// Adds one entity that nobody had, as pasting does.
#[derive(Debug)]
struct Pasted;

impl EntityOperation for Pasted {
    fn within(&self) -> Within {
        Within::Nowhere
    }

    fn removed(&mut self) -> Result<Vec<Entity>, RecordError> {
        Ok(Vec::new())
    }

    fn creates(&self) -> bool {
        true
    }

    fn added(&mut self) -> Result<Vec<Entity>, RecordError> {
        Ok(vec![Entity {
            uuid: 5,
            pos: [1.0; 3],
            data: data(1),
        }])
    }
}

#[test]
fn whoever_pays_pastes_neither_entities_nor_contents() {
    for pays in [false, true] {
        let mut shop = stone_shop(0);
        shop.bag.give("chest", 32 * 32 * 32);
        let operation = Operation::Block(Box::new(Scatter {
            bounds: area([0; 3], [15; 3]),
            seed: 1,
            to: vec![shop.sim.id("air")],
            chest: shop.sim.id("chest"),
        }));
        let (edit, settlement) = shop.place(operation, Gains::Nothing);
        let entities = Some(Box::new(Pasted) as _);
        shop.submit(Edit { entities, ..edit }, pays.then_some(settlement));
        assert!(shop.finish().changed > 0);
        let is_free = !pays;
        assert_eq!(!shop.sim.world.all_entities().is_empty(), is_free);
        assert_eq!(!shop.contents(&[]).is_empty(), is_free);
    }
}

#[test]
fn what_no_item_places_is_left_out_and_named() {
    let mut shop = stone_shop(0);
    shop.set(area([0; 3], [3, 0, 0]), "spawner");
    let summary = shop.finish();
    let missing = &summary.unpaid[0];
    assert_eq!((&*missing.name, missing.count), ("minecraft:spawner", 4));
    assert_eq!(missing.why, Lack::NoItem);
    assert_eq!(summary.changed, 0);
    // Water is free.
    shop.set(area([0; 3], [3, 0, 0]), "water");
    assert_eq!(shop.finish().changed, 4);
}

#[test]
fn a_turned_chest_keeps_what_is_in_it_now() {
    let at = BlockPos::new(1, 1, 1);
    let one = BlockBox::new(at, at);
    for (was, will) in [
        ("chest[facing=north]", "chest[facing=east]"),
        ("copper_chest", "exposed_copper_chest"),
    ] {
        let mut shop = stone_shop(0);
        shop.bag.give("exposed_copper_chest", 1);
        shop.sim.put(at, (shop.sim.id(was), Some(data(64))));
        shop.set(one, will);
        shop.finish();
        assert_eq!(shop.contents(&[]), [data(64)], "{was}");
        for (direction, state) in [(Undo, was), (Redo, will), (Undo, was)] {
            // Somebody takes it all out, and puts something else in.
            for now in [None, Some(data(5))] {
                shop.sim
                    .world
                    .set_state(at, shop.sim.world.state(at).unwrap());
                if let Some(data) = now.clone() {
                    let block = at.index();
                    shop.sim
                        .world
                        .set_block_entity(at, BlockEntity { block, data });
                }
                if now.is_none() && direction == Redo {
                    continue;
                }
                let expected: Vec<_> = now.into_iter().collect();
                shop.done(direction);
                assert_eq!(shop.sim.world.state(at), Some(shop.sim.id(state)));
                assert_eq!(shop.contents(&[]), expected, "{was}, {direction:?}");
                if direction == Undo && expected.is_empty() {
                    shop.done(Redo);
                }
            }
        }
    }
}

const CARTS: u128 = 12;

/// Moves carts, each with something else in it, and pays for the blocks.
fn move_carts(shop: &mut Shop) {
    let from = area([0; 3], [15; 3]);
    let (operation, entities) = relocate_all(&shop.sim, from, [14, 0, 0], "air", Some(80));
    let (edit, settlement) = shop.place(operation, Gains::Nothing);
    shop.submit(Edit { entities, ..edit }, Some(settlement));
}

fn cart_shop(seed: u64) -> Shop {
    let mut shop = stone_shop(0);
    let mut rng = Rng::new(seed);
    let carts = (1..=CARTS).map(|uuid| Entity {
        uuid,
        pos: [0; 3].map(|_| f64::from(rng.below(15)) + 0.5),
        data: data(100 + u32::try_from(uuid).unwrap()),
    });
    shop.sim.world.all_entities().extend(carts);
    shop
}

fn carts(shop: &mut Shop) -> Vec<Entity> {
    let mut all = shop.sim.world.all_entities().clone();
    all.sort_by_key(|entity| entity.uuid);
    all
}

fn what_is_in_carts_is_there_once(seed: u64) {
    let mut rng = Rng::new(seed);
    let mut shop = cart_shop(seed);
    let mut taken = Vec::new();
    for step in 0..14 {
        if step == 0 {
            move_carts(&mut shop);
        } else {
            let direction = [Undo, Redo][rng.below(2) as usize];
            let Some((edit, settlement)) = shop.replay(direction, true) else {
                continue;
            };
            shop.submit(edit, settlement);
        }
        let cancel = (rng.below(2) == 0).then(|| rng.below(60));
        for at in 0.. {
            if cancel == Some(at) {
                shop.sim.engine.cancel(SessionId(1));
            }
            if shop.step(true).is_some() {
                break;
            }
            let all = shop.sim.world.all_entities();
            if !all.is_empty() && rng.below(12) == 0 {
                let place = rng.below(u32::try_from(all.len()).unwrap()) as usize;
                let what = if rng.below(2) == 0 {
                    std::mem::replace(&mut all[place].data, data(0))
                } else {
                    all.swap_remove(place).data
                };
                taken.extend((what != data(0)).then_some(what));
            }
        }
        let all = carts(&mut shop);
        let mut ids: Vec<_> = all.iter().map(|cart| cart.uuid).collect();
        ids.dedup();
        assert_eq!(ids.len(), all.len(), "seed {seed}, step {step}");
        let inside = all.iter().map(|cart| &cart.data).chain(&taken);
        let mut inside: Vec<_> = inside.filter(|what| **what != data(0)).collect();
        let count = inside.len();
        inside.sort_by_key(|data| format!("{data:?}"));
        inside.dedup();
        assert_eq!(inside.len(), count, "seed {seed}, step {step}");
    }
}

#[test]
fn what_is_in_a_moved_entity_is_never_there_twice() {
    side_by_side(0..200, what_is_in_carts_is_there_once);
}

#[test]
fn wherever_an_undo_is_cancelled_moved_entities_come_back() {
    for cancelled in [Undo, Redo] {
        for ticks in 0..60 {
            let mut shop = cart_shop(4);
            let start = carts(&mut shop);
            move_carts(&mut shop);
            shop.finish();
            let moved = carts(&mut shop);
            assert_ne!(start, moved);
            if ticks == 0 {
                for (direction, expected) in [(Undo, &start), (Redo, &moved)] {
                    shop.done(direction);
                    assert_eq!(&carts(&mut shop), expected, "{direction:?}");
                }
            }
            if cancelled == Redo {
                shop.done(Undo);
            }
            let (edit, settlement) = shop.replay(cancelled, true).unwrap();
            shop.submit(edit, settlement);
            let mut is_over = false;
            for _ in 0..ticks {
                is_over |= shop.step(true).is_some();
            }
            shop.sim.engine.cancel(SessionId(1));
            if !is_over {
                shop.finish();
            }
            if shop.sim.history.next(Undo).is_some() {
                shop.done(Undo);
            }
            assert_eq!(carts(&mut shop), start, "{cancelled:?} after {ticks}");
            shop.done(Redo);
            assert_eq!(carts(&mut shop).len(), moved.len());
        }
    }
}
