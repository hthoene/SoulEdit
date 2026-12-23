//! Copying, turning and pasting, compared with going block by block.

use std::collections::HashMap;
use std::sync::Arc;

use super::{Clipboard, ContentBuilder, Copy, Filter, HeldClipboard, Missing, Paste};
use crate::common::nbt::{Compound, EncodedCompound, Tag};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos, SectionPos};
use crate::common::section::{BlockEntity, SectionContent};
use crate::common::shape::Shape;
use crate::common::state::{Axis, Block, StateId, StateTable, Turn};
use crate::common::testing::Rng;
use crate::engine::Memory;
use crate::mask;
use crate::op::{BlockOperation, Operation, SearchStep};
use crate::parse::Context;
use crate::pattern::Single;
use crate::sim::{SimClock, SimWorld, landscape, states};
use crate::world::OldWorld;

fn area(min: [i32; 3], max: [i32; 3]) -> BlockBox {
    let [a, b] = [min, max].map(|[x, y, z]| BlockPos::new(x, y, z));
    BlockBox::new(a, b)
}

fn blocks(area: BlockBox) -> impl Iterator<Item = BlockPos> {
    let (a, b) = (area.min(), area.max());
    (a.y..=b.y).flat_map(move |y| {
        (a.z..=b.z).flat_map(move |z| (a.x..=b.x).map(move |x| BlockPos::new(x, y, z)))
    })
}

fn data(number: i32) -> EncodedCompound {
    let data = Compound::from_iter([(Box::from("own"), Tag::Int(number))]);
    EncodedCompound::new(&data).unwrap()
}

/// A world with every state of the table and data in each block that takes some.
fn mixed(table: &StateTable, area: BlockBox, seed: u64) -> SimWorld {
    let mut rng = Rng::new(seed);
    let all: Vec<StateId> = table.states().collect();
    let with_data = table.with_fact(crate::common::state::Fact::BlockEntity);
    let mut world = SimWorld::new(-4..=19, all[0], SimClock::default());
    for (number, at) in (0..).zip(blocks(area)) {
        let state = all[rng.below(u32::try_from(all.len()).unwrap()) as usize];
        world.set_state(at, state);
        if with_data.contains(state) {
            world.set_block_entity(at, entity(at, number));
        }
    }
    world
}

fn entity(at: BlockPos, number: i32) -> BlockEntity {
    BlockEntity {
        block: at.index(),
        data: data(number),
    }
}

fn data_at(world: &dyn OldWorld, at: BlockPos) -> Option<EncodedCompound> {
    let entities = &world.section(at.section())?.block_entities;
    let entity = entities.iter().find(|entity| entity.block == at.index())?;
    Some(entity.data.clone())
}

fn order(shape: impl Shape + 'static, origin: BlockPos, table: &StateTable) -> Copy {
    Copy {
        clipboard: Arc::new(Clipboard::new(shape.bounds(), origin)),
        shape: Arc::new(shape),
        mask: None,
        air: table.parse("air").unwrap(),
        cut: None,
        memory: Arc::new(Memory::new(1 << 30)),
        spare: 0,
        max_block_entities: u64::MAX,
        shared: Arc::default(),
    }
}

/// Runs a copy to its end and answers what follows.
fn run(copy: Copy, world: &SimWorld) -> Option<Operation> {
    let Operation::Search(mut search) = copy.into_operation() else {
        unreachable!()
    };
    let mut chunks = Vec::new();
    loop {
        match search.step(&chunks, world) {
            SearchStep::Read(next) => chunks = next,
            SearchStep::Go(operation) => return Some(operation),
            SearchStep::Done => return None,
        }
    }
}

fn copied(area: BlockBox, origin: BlockPos, world: &SimWorld, table: &StateTable) -> HeldClipboard {
    let copy = order(area, origin, table);
    let clipboard = Arc::clone(&copy.clipboard);
    assert_eq!(clipboard.content().unwrap_err(), Missing::Pending);
    assert!(run(copy, world).is_none());
    HeldClipboard::new(clipboard)
}

type Pasted = HashMap<BlockPos, (StateId, Option<EncodedCompound>)>;

/// What a paste puts where.
fn paste(held: &HeldClipboard, at: BlockPos, table: &Arc<StateTable>, filter: Filter) -> Pasted {
    let bounds = held.bounds_at(at);
    let paste = Paste {
        tile: held.tile(table, filter),
        corner: bounds.min(),
        bounds,
        shared: Arc::default(),
    };
    let nothing = SimWorld::new(0..=0, StateId::KEEP, SimClock::default());
    let mut pasted = Pasted::new();
    for chunk in bounds.chunks() {
        for y in bounds.section_heights() {
            let mut new = SectionContent::keep(y);
            paste.compute(chunk.section(y), &nothing, &mut new);
            for block in crate::common::pos::BlockIndex::all() {
                let entity = new.block_entities.iter().find(|e| e.block == block);
                let entity = entity.map(|entity| entity.data.clone());
                let state = new.blocks.get(block);
                if state == StateId::KEEP {
                    assert_eq!(entity, None);
                } else {
                    pasted.insert(chunk.section(y).block(block), (state, entity));
                }
            }
        }
    }
    pasted
}

fn turns() -> Vec<Turn> {
    let mut turns = Vec::new();
    for x in 0..4 {
        for y in 0..4 {
            for mirror in [Turn::IDENTITY, Turn::mirror(Axis::X), Turn::mirror(Axis::Y)] {
                let turn = Turn::around(Axis::X, x).then(Turn::around(Axis::Y, y));
                turns.push(turn.then(mirror).then(Turn::around(Axis::Z, x / 2)));
            }
        }
    }
    turns
}

#[test]
fn every_turn_puts_each_block_where_it_belongs() {
    let table = Arc::new(states());
    let from = area([-7, 13, 30], [12, 34, 41]);
    let origin = BlockPos::new(-20, 14, 35);
    let world = mixed(&table, from, 1);
    let held = copied(from, origin, &world, &table);
    let content = held.clipboard.content().unwrap();
    assert_eq!(content.blocks(), from.volume());
    assert!(content.block_entities() > 100);
    for (number, turn) in (0..).zip(turns()) {
        let at = BlockPos::new(100 + number, 50, -200 - number * 3);
        let expected: Pasted = blocks(from)
            .map(|pos| {
                let offset = [pos.x - origin.x, pos.y - origin.y, pos.z - origin.z];
                let state = table.turned(world.state(pos).unwrap(), turn);
                (
                    at.offset(turn.offset(offset)),
                    (state, data_at(&world, pos)),
                )
            })
            .collect();
        let pasted = paste(&held.turned(turn), at, &table, Filter::default());
        assert!(pasted == expected, "{turn:?}");
    }
}

#[test]
fn turning_back_gives_the_original() {
    let table = Arc::new(states());
    let from = area([0, 0, 0], [9, 5, 17]);
    let origin = BlockPos::new(3, 1, 4);
    let world = mixed(&table, from, 2);
    let held = copied(from, origin, &world, &table);
    let original = paste(&held, origin, &table, Filter::default());
    for axis in [Axis::X, Axis::Y, Axis::Z] {
        let quarter = Turn::around(axis, 1);
        let four = (0..4).fold(held.clone(), |held, _| held.turned(quarter));
        assert_eq!(four.turn, Turn::IDENTITY);
        assert_eq!(paste(&four, origin, &table, Filter::default()), original);
        let mirror = Turn::mirror(axis);
        let twice = held.turned(mirror).turned(mirror);
        assert_eq!(paste(&twice, origin, &table, Filter::default()), original);
    }
}

#[test]
fn stairs_chests_and_signs_turn_with_the_building() {
    let table = Arc::new(states());
    let state = |text: &str| table.parse(text).unwrap();
    let mut world = SimWorld::new(0..=1, state("air"), SimClock::default());
    let row = [
        "oak_stairs[facing=north,shape=inner_left]",
        "chest[facing=north,type=left]",
        "oak_sign[rotation=0]",
        "oak_fence[east=true,north=false,south=false,west=false]",
    ];
    for (x, text) in (0..).zip(row) {
        world.set_state(BlockPos::new(x, 5, 0), state(text));
    }
    let at = BlockPos::new(1, 5, 0);
    world.set_block_entity(at, entity(at, 5));
    let held = copied(
        area([0, 5, 0], [3, 5, 0]),
        BlockPos::new(0, 5, 0),
        &world,
        &table,
    );
    let at = BlockPos::new(0, 0, 0);
    let half = paste(
        &held.turned(Turn::around(Axis::Y, 2)),
        at,
        &table,
        Filter::default(),
    );
    let mirrored = paste(
        &held.turned(Turn::mirror(Axis::X)),
        at,
        &table,
        Filter::default(),
    );
    let expected = [
        (
            "oak_stairs[facing=south,shape=inner_left]",
            "oak_stairs[facing=north,shape=inner_right]",
        ),
        (
            "chest[facing=south,type=left]",
            "chest[facing=north,type=right]",
        ),
        ("oak_sign[rotation=8]", "oak_sign[rotation=0]"),
        (
            "oak_fence[east=false,north=false,south=false,west=true]",
            "oak_fence[east=false,north=false,south=false,west=true]",
        ),
    ];
    for (x, (turned, flipped)) in (0..).zip(expected) {
        let at = BlockPos::new(-x, 0, 0);
        assert_eq!(half[&at].0, state(turned));
        assert_eq!(mirrored[&at].0, state(flipped));
        let entity = (x == 1).then(|| data(5));
        assert_eq!((&half[&at].1, &mirrored[&at].1), (&entity, &entity));
    }
}

/// Every second column of a box.
#[derive(Debug)]
struct Stripes(BlockBox);

impl Shape for Stripes {
    fn bounds(&self) -> BlockBox {
        self.0
    }

    fn blocks_in(&self, section: SectionPos) -> crate::common::section::BlockSet {
        let mut set = self.0.blocks_in(section);
        for block in self.0.blocks_in(section).iter() {
            if block.get() % 2 == 1 {
                set.remove(block);
            }
        }
        set
    }
}

#[test]
fn what_lies_outside_the_shape_is_nothing_and_what_does_not_match_is_air() {
    let table = Arc::new(states());
    let (air, chest) = (table.parse("air").unwrap(), table.parse("chest").unwrap());
    let from = area([0, 0, 0], [20, 3, 3]);
    let mut world = mixed(&table, from, 3);
    world.set_state(BlockPos::new(2, 0, 0), chest);
    let context = Context::new(Arc::clone(&table), landscape(1).1.biomes, from, 1);
    let mut copy = order(Stripes(from), from.min(), &table);
    copy.mask = Some(mask::parse("chest", &context).unwrap());
    let clipboard = Arc::clone(&copy.clipboard);
    assert!(run(copy, &world).is_none());
    let held = HeldClipboard::new(clipboard);
    let pasted = paste(&held, from.min(), &table, Filter::default());
    assert_eq!(pasted.len() as u64, from.volume() / 21 * 11);
    let kind = |state| table.block_of(state).map(Block::name);
    for (at, (state, entity)) in pasted {
        let old = world.state(at).unwrap();
        let is_chest = kind(old) == kind(chest);
        assert_eq!(state, if is_chest { old } else { air }, "{at:?}");
        assert_eq!(entity, data_at(&world, at).filter(|_| is_chest));
    }
}

#[test]
fn a_filter_is_asked_where_the_blocks_were_copied() {
    let table = Arc::new(states());
    let from = area([10, 10, 10], [33, 20, 20]);
    let origin = BlockPos::new(12, 15, 11);
    let world = mixed(&table, from, 4);
    let held = copied(from, origin, &world, &table);
    let context = Context::new(Arc::clone(&table), landscape(1).1.biomes, from, 1);
    let state = |text: &str| table.parse(text).unwrap();
    let kind = |at: BlockPos, text: &str| {
        from.contains(at) && {
            let state = world.state(at).unwrap();
            table.block_of(state).map(Block::name)
                == table.block_of(table.parse(text).unwrap()).map(Block::name)
        }
    };
    let turn = Turn::around(Axis::Z, 1);
    let at = BlockPos::new(0, 100, 0);
    let filter = || Filter {
        skipped: [state("air")].into_iter().collect(),
        mask: Some(mask::parse(">oak_stairs", &context).unwrap()),
    };
    let pasted = paste(&held.turned(turn), at, &table, filter());
    let expected: Vec<_> = blocks(from)
        .filter(|&pos| kind(pos.offset([0, -1, 0]), "oak_stairs") && !kind(pos, "air"))
        .collect();
    assert!(expected.len() > 100);
    assert_eq!(pasted.len(), expected.len());
    for pos in expected {
        let offset = [pos.x - origin.x, pos.y - origin.y, pos.z - origin.z];
        assert!(pasted.contains_key(&at.offset(turn.offset(offset))));
    }
}

#[test]
fn a_cut_fills_the_same_blocks_afterwards() {
    let table = states();
    let from = area([0, 0, 0], [40, 40, 40]);
    let world = mixed(&table, area([0, 0, 0], [5, 5, 5]), 5);
    let mut cut = order(from, from.min(), &table);
    cut.cut = Some(Box::new(Single(table.parse("air").unwrap())));
    let clipboard = Arc::clone(&cut.clipboard);
    let Some(Operation::Block(fill)) = run(cut, &world) else {
        panic!("a cut goes on");
    };
    assert_eq!(fill.bounds(), from);
    assert_eq!(clipboard.content().unwrap().blocks(), from.volume());
}

#[test]
fn too_large_a_copy_is_given_up() {
    let table = states();
    let from = area([0, 0, 0], [15, 15, 63]);
    let world = mixed(&table, from, 6);
    let attempt = |change: fn(&mut Copy)| {
        let mut copy = order(from, from.min(), &table);
        change(&mut copy);
        copy.cut = Some(Box::new(Single(table.parse("air").unwrap())));
        let (clipboard, memory) = (Arc::clone(&copy.clipboard), Arc::clone(&copy.memory));
        let goes_on = run(copy, &world).is_some();
        let missing = clipboard.content().err();
        assert_eq!(goes_on, missing.is_none());
        drop(clipboard);
        assert_eq!(memory.used(), 0);
        missing
    };
    let full = Some(Missing::MemoryFull);
    let many = Some(Missing::TooManyBlockEntities);
    assert_eq!(attempt(|copy| copy.max_block_entities = 5), many);
    assert_eq!(
        attempt(|copy| copy.memory = Arc::new(Memory::new(10))),
        full
    );
    assert_eq!(
        attempt(|copy| copy.memory = Arc::new(Memory::new(9_000))),
        full
    );
    let replaces = |copy: &mut Copy| {
        copy.memory = Arc::new(Memory::new(10));
        copy.spare = 1 << 20;
    };
    assert_eq!(attempt(replaces), None);
    // More sections than there is memory for their list.
    let world = BlockPos::new(29_999_999, 319, 29_999_999);
    let all = BlockBox::new(BlockPos::new(-30_000_000, -64, -30_000_000), world);
    let builder = ContentBuilder::new(&all, &Arc::new(Memory::new(1 << 26)), 0);
    assert_eq!(builder.err(), full);
}

#[test]
fn chunks_that_are_not_loaded_stay_out_of_the_clipboard() {
    let table = states();
    let from = area([0, 0, 0], [31, 0, 0]);
    let world = mixed(&table, from, 7);
    let copy = order(from, from.min(), &table);
    let clipboard = Arc::clone(&copy.clipboard);
    let Operation::Search(mut search) = copy.into_operation() else {
        unreachable!()
    };
    let SearchStep::Read(chunks) = search.step(&[], &world) else {
        panic!("a copy reads first");
    };
    assert_eq!(chunks.len(), 2);
    // The engine leaves out what is not loaded.
    let loaded = Loaded(&world, chunks[0]);
    assert!(matches!(search.step(&chunks, &loaded), SearchStep::Done));
    assert_eq!(clipboard.content().unwrap().blocks(), 16);
}

/// A world of which one chunk is loaded.
struct Loaded<'a>(&'a SimWorld, ChunkPos);

impl OldWorld for Loaded<'_> {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        self.0.section(at).filter(|_| at.chunk() == self.1)
    }
}
