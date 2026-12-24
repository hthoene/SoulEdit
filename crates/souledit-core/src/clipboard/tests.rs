//! Copying, turning and pasting, compared with going block by block.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::sync::Arc;

use super::{
    Clipboard, ContentBuilder, Copies, Copy, Filter, HeldClipboard, Missing, Opening, Paste, Room,
    Storing, Vault,
};
use crate::common::biome::BiomeId;
use crate::common::nbt::{Compound, EncodedCompound, Tag};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, ChunkPos, SectionPos};
use crate::common::section::{BlockEntity, BlockSet, Section, SectionContent};
use crate::common::shape::{Ellipsoid, Shape};
use crate::common::slant::Pose;
use crate::common::state::{
    Axis, Block, DataVersion, Fact, StateId, StateSet, StateTable, StateTableBuilder, Turn,
};
use crate::common::storage::Storage as _;
use crate::common::testing::{Rng, block_states, side_by_side};
use crate::engine::Memory;
use crate::foreign::Filled;
use crate::history::Tables;
use crate::mask;
use crate::op::{BlockOperation, Given, Operation, SearchStep};
use crate::parse::Context;
use crate::pattern::Single;
use crate::sim::{Renaming, SimClock, SimDisk, SimWorld, landscape, states, states_of};
use crate::world::{Entity, OldWorld, WorldAccess};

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
        copies: None,
        biomes: false,
        entities: None,
        room: Room::of(Arc::new(Memory::new(1 << 30))),
        max_block_entities: u64::MAX,
        shared: Arc::default(),
    }
}

/// Runs a copy to its end and answers what follows.
fn run(copy: Copy, world: &SimWorld) -> Option<Operation> {
    let Operation::Search(mut search) = copy.into_operation().0 else {
        unreachable!()
    };
    let mut chunks = Vec::new();
    loop {
        match search.whole_step(&chunks, world) {
            SearchStep::Read(next) => chunks = next,
            SearchStep::Go(operation) => return Some(operation),
            SearchStep::Done | SearchStep::Again => return None,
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
        biomes: false,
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
        assert_eq!(four.pose, Pose::IDENTITY);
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

#[test]
fn at_any_angle_each_block_has_the_source_that_lies_nearest() {
    let table = Arc::new(states());
    let from = area([-7, 13, 30], [12, 24, 41]);
    let origin = BlockPos::new(-20, 14, 35);
    let world = mixed(&table, from, 1);
    let held = copied(from, origin, &world, &table);
    let count = held.clipboard.content().unwrap().block_entities();
    let at = BlockPos::new(100, 50, -200);
    let poses = [
        Pose::around(Axis::Y, 45.0),
        Pose::around(Axis::Y, 200.3).then(Turn::mirror(Axis::X)),
        Pose::around(Axis::Y, 30.0).then(Pose::around(Axis::X, 77.0)),
        Pose::around(Axis::Z, -10.0),
    ];
    for pose in poses {
        let sides = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|s| pose.vector(s));
        let pasted = paste(&held.turned(pose), at, &table, Filter::default());
        let own = held.turned(pose).bounds_at(at);
        let (mut found, mut data) = (0, Vec::new());
        // One more to each side: nothing may be missing at the edge of the box either.
        for pos in blocks(own.grown(1)) {
            let away = [pos.x - at.x, pos.y - at.y, pos.z - at.z].map(f64::from);
            let source = sides.map(|side| (0..3).map(|i| side[i] * away[i]).sum::<f64>());
            #[allow(clippy::cast_possible_truncation, reason = "near the origin")]
            let [x, y, z] = source.map(|part| part.round() as i32);
            let source_pos = origin.offset([x, y, z]);
            let is_clear = source.iter().all(|p| (p - p.floor() - 0.5).abs() > 1e-6);
            if !is_clear {
                continue;
            }
            let expected = from.contains(source_pos).then(|| {
                let state = world.state(source_pos).unwrap();
                table.posed(state, &pose)
            });
            assert_eq!(pasted.get(&pos).map(|(state, _)| *state), expected);
            if let Some((_, Some(entity))) = pasted.get(&pos) {
                assert_eq!(Some(entity.clone()), data_at(&world, source_pos));
                data.push(entity.clone());
            }
            found += u64::from(expected.is_some());
        }
        assert!(
            found.abs_diff(from.volume()) < from.volume() / 10,
            "{found}"
        );
        // Each chest at most once, and few of them get lost.
        let all = data.len() as u64;
        assert!((1..data.len()).all(|n| !data[..n].contains(&data[n])));
        assert!(all > count * 3 / 4 && all <= count, "{all} of {count}");
    }
}

#[test]
fn angles_that_add_up_to_quarter_turns_are_exact() {
    let table = Arc::new(states());
    let from = area([0, 0, 0], [9, 5, 17]);
    let origin = BlockPos::new(3, 1, 4);
    let held = copied(from, origin, &mixed(&table, from, 2), &table);
    let four = (0..4).fold(held.clone(), |held, _| {
        held.turned(Pose::around(Axis::Y, 45.0))
    });
    let half = held.turned(Turn::around(Axis::Y, 2));
    let [four, half] = [four, half].map(|held| paste(&held, origin, &table, Filter::default()));
    assert_eq!(four, half);
}

#[test]
fn what_holds_items_is_never_there_twice() {
    let table = Arc::new(states());
    let state = |text: &str| table.parse(text).unwrap();
    let mut world = SimWorld::new(0..=1, state("air"), SimClock::default());
    let from = area([0, 5, 0], [15, 5, 15]);
    for (number, at) in (0..).zip(blocks(from)) {
        let kind = if at.x < 8 { "chest" } else { "player_head" };
        world.set_state(at, state(kind));
        let items = Compound::from_iter([(Box::from("Items"), Tag::Int(number))]);
        let data = if at.x < 8 {
            EncodedCompound::new(&items).unwrap()
        } else {
            data(number)
        };
        let block = at.index();
        world.set_block_entity(at, BlockEntity { block, data });
    }
    let held = copied(from, from.min(), &world, &table);
    let held = held.turned(Pose::around(Axis::Y, 45.0));
    for skips_air in [false, true] {
        let mut filter = Filter::default();
        if skips_air {
            filter.skipped.insert(state("air"));
        }
        let pasted = paste(&held, from.min(), &table, filter);
        let count = |kind: &str, has_data: bool| {
            let is_kind = |state| table.block_of(state).unwrap().name() == kind;
            let all = pasted.values();
            all.filter(|(state, data)| is_kind(*state) && data.is_some() == has_data)
                .count()
        };
        assert!(count("minecraft:chest", true) > 90);
        assert_eq!(count("minecraft:chest", false), 0);
        assert!(count("minecraft:player_head", false) > 5);
        assert_eq!(count("minecraft:air", false) > 5, !skips_air);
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
        biomes: false,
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
        let (clipboard, memory) = (Arc::clone(&copy.clipboard), Arc::clone(&copy.room.memory));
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
        attempt(|copy| copy.room.memory = Arc::new(Memory::new(10))),
        full
    );
    assert_eq!(
        attempt(|copy| copy.room.memory = Arc::new(Memory::new(9_000))),
        full
    );
    let replaces = |copy: &mut Copy| {
        copy.room.memory = Arc::new(Memory::new(10));
        copy.room.spare = 1 << 20;
    };
    assert_eq!(attempt(replaces), None);
    // More sections than there is memory for their list.
    let world = BlockPos::new(29_999_999, 319, 29_999_999);
    let all = BlockBox::new(BlockPos::new(-30_000_000, -64, -30_000_000), world);
    let builder = ContentBuilder::new(&all, Room::of(Arc::new(Memory::new(1 << 26))));
    assert_eq!(builder.err(), full);
}

#[test]
fn chunks_that_are_not_loaded_stay_out_of_the_clipboard() {
    let table = states();
    let from = area([0, 0, 0], [31, 0, 0]);
    let world = mixed(&table, from, 7);
    let copy = order(from, from.min(), &table);
    let clipboard = Arc::clone(&copy.clipboard);
    let Operation::Search(mut search) = copy.into_operation().0 else {
        unreachable!()
    };
    let SearchStep::Read(chunks) = search.whole_step(&[], &world) else {
        panic!("a copy reads first");
    };
    assert_eq!(chunks.len(), 2);
    // The engine leaves out what is not loaded.
    let loaded = Loaded(&world, chunks[0]);
    assert!(matches!(
        search.whole_step(&chunks, &loaded),
        SearchStep::Done
    ));
    assert_eq!(clipboard.content().unwrap().blocks(), 16);
}

/// A world of which one chunk is loaded.
struct Loaded<'a>(&'a SimWorld, ChunkPos);

impl OldWorld for Loaded<'_> {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        self.0.section(at).filter(|_| at.chunk() == self.1)
    }
}

/// Carries out a block operation, chunk by chunk as the engine does.
fn carry_out(operation: Operation, world: &mut SimWorld) {
    let Operation::Block(operation) = operation else {
        panic!("copies are blocks");
    };
    let old = world.clone();
    let bounds = operation.bounds();
    let mut chunks = operation.chunks().unwrap_or(bounds.chunks().collect());
    chunks.sort_unstable_by_key(|chunk| (chunk.x, chunk.z));
    chunks.dedup();
    for chunk in chunks {
        for y in bounds.section_heights() {
            let mut new = [SectionContent::keep(y)];
            operation.compute(chunk.section(y), &old, &mut new[0]);
            let entities = &new[0].block_entities;
            let mut places: Vec<_> = entities.iter().map(|e| e.block.get()).collect();
            places.sort_unstable();
            places.dedup();
            assert_eq!(places.len(), entities.len(), "one block has data twice");
            world.write(chunk, &new).unwrap();
        }
    }
}

#[test]
fn copies_equal_those_made_block_by_block_from_the_world_before() {
    type Case = (
        [i32; 3],
        u32,
        bool,
        Option<&'static str>,
        Option<&'static str>,
    );
    let cases: [Case; 14] = [
        ([3, 0, 0], 1, false, None, Some("air")),
        ([-5, 2, 1], 1, true, None, Some("stone")),
        ([0, 1, 0], 1, false, None, Some("chest[facing=north]")),
        (
            [1, 0, 0],
            1,
            true,
            Some("chest,stone"),
            Some("chest[facing=north]"),
        ),
        ([0, 0, -7], 1, false, Some("!chest"), Some("air")),
        ([200, 0, -300], 1, false, None, Some("air")),
        ([0, 0, 0], 1, false, None, Some("stone")),
        ([20, 0, 0], 4, false, None, None),
        ([0, -11, 0], 3, true, None, None),
        ([1, 0, 0], 40, true, None, None),
        ([-2, 1, 3], 7, false, Some("chest"), None),
        ([-2, 1, 3], 7, true, Some("chest"), None),
        ([90, 0, 90], 5, true, None, None),
        ([0, 0, 0], 2, false, Some("stone"), None),
    ];
    let table = Arc::new(states());
    let airs = table.with_fact(Fact::Air);
    let air = table.parse("air").unwrap();
    let from = area([-9, 60, 5], [10, 70, 18]);
    let round = Ellipsoid::new(BlockPos::new(0, 65, 11), [8.0, 5.0, 6.0]);
    for (seed, (step, count, no_air, mask, left)) in (0..).zip(cases) {
        let mut world = mixed(&table, from.grown(12), seed);
        let mut rng = Rng::new(seed);
        for at in blocks(from.grown(12)) {
            if rng.below(2) == 0 {
                world.set_state(at, air);
            }
        }
        let shape: Arc<dyn Shape> = if seed % 2 == 0 {
            Arc::new(from)
        } else {
            Arc::new(round)
        };
        let context = Context::new(Arc::clone(&table), landscape(1).1.biomes, from, 1);
        let mask = || mask.map(|text| mask::parse(text, &context).unwrap());
        let choice = mask();
        let matches = |at: BlockPos| {
            let mut set: BlockSet = [at.index()].into_iter().collect();
            if let Some(mask) = &choice {
                mask.retain(at.section(), &world, &mut set);
            }
            !set.is_empty()
        };
        let source: Vec<_> = blocks(from)
            .filter(|at| shape.blocks_in(at.section()).contains(at.index()))
            .map(|at| (at, matches(at), world.state(at).unwrap()))
            .collect();
        let mut expected = HashMap::new();
        if let Some(left) = left {
            for &(at, matches, state) in &source {
                if matches && !(no_air && airs.contains(state)) {
                    expected.insert(at, (table.parse(left).unwrap(), None));
                }
            }
        }
        for number in 1..=count.cast_signed() {
            for &(at, matches, state) in &source {
                let state = if matches { state } else { air };
                if !(no_air && airs.contains(state)) {
                    let data = data_at(&world, at).filter(|_| matches);
                    expected.insert(at.offset(step.map(|step| step * number)), (state, data));
                }
            }
        }

        let first = BlockBox::new(from.min().offset(step), from.max().offset(step));
        let far = step.map(|step| step * count.cast_signed());
        let last = BlockBox::new(from.min().offset(far), from.max().offset(far));
        let bounds = first.union(&last);
        let mut copy = order(from, from.min(), &table);
        copy.shape = shape;
        copy.mask = mask();
        copy.cut = left.map(|left| -> Box<dyn crate::pattern::Pattern> {
            Box::new(Single(table.parse(left).unwrap()))
        });
        let skipped = if no_air {
            airs.clone()
        } else {
            StateSet::new()
        };
        copy.copies = Some(Copies::new(
            Arc::clone(&copy.clipboard),
            (step, count),
            bounds,
            (skipped, false),
            (&table, Arc::default(), 1),
        ));
        let before = world.clone();
        let operation = run(copy, &world).unwrap();
        assert_eq!(operation.chunks().is_some(), step[2].abs() >= 90, "{seed}");
        carry_out(operation, &mut world);
        // Fresh data and none are the same to a player.
        let fresh = EncodedCompound::new(&Compound::new()).unwrap();
        for at in blocks(from).chain(expected.keys().copied()) {
            let old = (before.state(at).unwrap(), data_at(&before, at));
            let expected = expected.get(&at).cloned().unwrap_or(old);
            let data = data_at(&world, at).filter(|data| *data != fresh);
            assert_eq!((world.state(at).unwrap(), data), expected, "{seed} {at:?}");
        }
    }
}

#[test]
fn nothing_is_taken_away_that_was_not_copied() {
    let table = Arc::new(states());
    let from = area([0, 0, 0], [31, 3, 3]);
    let mut world = mixed(&table, from, 8);
    let mut copy = order(from, from.min(), &table);
    copy.cut = Some(Box::new(Single(table.parse("stone").unwrap())));
    let to = area([0, 20, 0], [31, 23, 3]);
    let copies = Copies::new(
        Arc::clone(&copy.clipboard),
        ([0, 20, 0], 1),
        to,
        (StateSet::new(), false),
        (&table, Arc::default(), 1),
    );
    copy.copies = Some(copies);
    let Operation::Search(mut search) = copy.into_operation().0 else {
        unreachable!()
    };
    assert_eq!(search.bounds(), from.union(&to));
    let SearchStep::Read(chunks) = search.whole_step(&[], &world) else {
        panic!("a copy reads first");
    };
    let loaded = Loaded(&world, chunks[0]);
    let SearchStep::Go(operation) = search.whole_step(&chunks, &loaded) else {
        panic!("copies follow");
    };
    // The second chunk is loaded now.
    let before = world.clone();
    carry_out(operation, &mut world);
    for at in blocks(from) {
        let is_copied = at.section().chunk() == chunks[0];
        let expected = if is_copied {
            table.parse("stone").unwrap()
        } else {
            before.state(at).unwrap()
        };
        assert_eq!(world.state(at), Some(expected));
        let copy = if is_copied { at } else { at.offset([0, 20, 0]) };
        assert_eq!(world.state(at.offset([0, 20, 0])), before.state(copy));
    }
}

/// Everything a paste puts somewhere, with biomes.
fn paste_all(
    held: &HeldClipboard,
    at: BlockPos,
    table: &Arc<StateTable>,
    mask: Option<Box<dyn mask::Mask>>,
) -> std::io::Result<Vec<SectionContent>> {
    let filter = Filter {
        mask,
        biomes: true,
        ..Filter::default()
    };
    let tile = held.tile(table, filter);
    let bounds = held.bounds_at(at);
    let mut all = Vec::new();
    for chunk in bounds.chunks() {
        for y in bounds.section_heights() {
            let at = chunk.section(y);
            let mut new = SectionContent::keep(y);
            let set = BlockSet::from_box(at, &bounds);
            super::paste::put(&*tile, bounds.min(), (at, &set), &mut new)?;
            all.push(new);
        }
    }
    Ok(all)
}

fn same(one: &[SectionContent], other: &[SectionContent]) -> bool {
    let is_same = |one: &SectionContent, other: &SectionContent| {
        let biome = |content: &SectionContent, block| {
            let biomes = content.biomes.as_ref();
            biomes.map_or(BiomeId::KEEP, |biomes| biomes.get(block))
        };
        let mut blocks = crate::common::pos::BlockIndex::all();
        blocks.all(|block| {
            one.blocks.get(block) == other.blocks.get(block)
                && biome(one, block) == biome(other, block)
        }) && one.block_entities == other.block_entities
    };
    one.len() == other.len()
        && one
            .iter()
            .zip(other)
            .all(|(one, other)| is_same(one, other))
}

fn tables(states: &Arc<StateTable>) -> Tables {
    Tables {
        states: Arc::clone(states),
        biomes: landscape(1).1.biomes,
        upgrade: None,
    }
}

/// Writes a clipboard to disk and answers the name of its file, which stays.
fn store(clipboard: &Arc<Clipboard>, vault: &Arc<Vault>, tables: Tables) -> String {
    let storing = Storing::new(Arc::clone(clipboard), (vault, 1 << 30), tables);
    let mut storing = storing.unwrap().expect("it is not there yet");
    while !storing.step().unwrap() {}
    let file = clipboard.content().unwrap().file().unwrap();
    file.keep(true);
    file.name().to_owned()
}

fn open(disk: SimDisk, name: &str, tables: Tables) -> std::io::Result<HeldClipboard> {
    let memory = Arc::new(Memory::new(1 << 20));
    let mut opening = Opening::new(Vault::new(disk), name.to_owned(), tables, memory);
    loop {
        if let Some(clipboard) = opening.step()? {
            return Ok(HeldClipboard::new(Arc::new(clipboard)));
        }
    }
}

#[test]
fn on_disk_and_after_a_restart_a_clipboard_is_what_it_was_in_memory() {
    let table = Arc::new(states());
    let from = area([-7, 13, 30], [12, 40, 41]);
    let origin = BlockPos::new(-20, 14, 35);
    let mut world = mixed(&table, from, 9);
    for at in blocks(from) {
        world.set_biome(
            at,
            BiomeId::new((at.x + at.y).rem_euclid(3).unsigned_abs()).unwrap(),
        );
    }
    let entities: Vec<_> = (1..40)
        .map(|uuid| Entity {
            uuid,
            pos: [-4.5, 13.0, 31.0 + f64::from(u8::try_from(uuid).unwrap())],
            data: data(5),
        })
        .collect();
    let inside = 10;
    let copied = |room: Room| {
        let mut copy = order(from, origin, &table);
        copy.biomes = true;
        copy.entities = Some(inside);
        copy.room = room;
        let clipboard = Arc::clone(&copy.clipboard);
        let (Operation::Search(mut search), Some(mut carry)) = copy.into_operation() else {
            unreachable!()
        };
        carry.found(entities.clone());
        let mut chunks = Vec::new();
        while let SearchStep::Read(next) = search.whole_step(&chunks, &world) {
            chunks = next;
        }
        HeldClipboard::new(clipboard)
    };
    let in_memory = copied(Room::of(Arc::new(Memory::new(1 << 30))));
    let disk = SimDisk::default();
    let vault = Vault::new(disk.clone());
    let memory = Arc::new(Memory::new(30_000));
    let room = Room {
        memory: Arc::clone(&memory),
        spare: 0,
        vault: Some(Arc::clone(&vault)),
        max_file: 1 << 30,
    };
    let on_disk = copied(room.clone());
    assert!(memory.used() <= memory.limit());
    assert_eq!(disk.names().unwrap().len(), 1);

    let biomes = landscape(1).1.biomes;
    let mask = || {
        let context = Context::new(Arc::clone(&table), Arc::clone(&biomes), from, 1);
        mask::parse(">oak_stairs", &context).ok()
    };
    let is_same = |other: &HeldClipboard| {
        let of = |held: &HeldClipboard| {
            let content = held.clipboard.content().unwrap();
            let counts = (content.blocks(), content.block_entities());
            (counts, content.entities().unwrap().into_owned())
        };
        assert_eq!(of(other), of(&in_memory));
        assert_eq!(of(other).1.len() as u64, inside);
        side_by_side(turns().into_iter().step_by(5), |turn| {
            let paste = |held: &HeldClipboard, mask| {
                paste_all(&held.turned(turn), origin, &table, mask).unwrap()
            };
            assert!(same(&paste(other, None), &paste(&in_memory, None)));
            assert!(same(&paste(other, mask()), &paste(&in_memory, mask())));
        });
    };
    is_same(&on_disk);

    // One half lies there already, of the other one nothing.
    let names = [&on_disk, &in_memory].map(|held| store(&held.clipboard, &vault, tables(&table)));
    let after = disk.restarted(true);
    for name in &names {
        is_same(&open(after.clone(), name, tables(&table)).unwrap());
    }

    // Whoever gets it from its owner has a file of their own.
    let other = SimDisk::default();
    let given = on_disk.clipboard.for_another().unwrap();
    let theirs = store(&Arc::new(given), &Vault::new(other.clone()), tables(&table));
    assert_eq!(other.names().unwrap(), std::slice::from_ref(&theirs));
    is_same(&open(other.restarted(true), &theirs, tables(&table)).unwrap());

    // Damage is found, wherever it is.
    let whole = after.content(&names[0]).unwrap();
    let expected = paste_all(&in_memory, origin, &table, None).unwrap();
    side_by_side((0..whole.len()).step_by(whole.len() / 150), |at| {
        let after = after.restarted(false);
        let mut bytes = whole.clone();
        bytes[at] ^= 16;
        after.set_content("clipboard-1", bytes);
        let opened = open(after.clone(), "clipboard-1", tables(&table));
        let pasted = opened.and_then(|held| paste_all(&held, origin, &table, None));
        assert!(
            pasted.is_err_and(|error| error.kind() != ErrorKind::NotFound) || {
                // Only the entities are read later.
                let held = open(after.clone(), "clipboard-1", tables(&table)).unwrap();
                held.clipboard.content().unwrap().entities().is_err()
                    && same(&paste_all(&held, origin, &table, None).unwrap(), &expected)
            }
        );
    });

    // Nothing stays that nobody needs.
    let kept = names.len();
    drop(copied(room.clone()));
    assert_eq!(disk.names().unwrap().len(), kept + 1);
    vault.tidy();
    assert_eq!(disk.names().unwrap().len(), kept);
    vault.clear_but(Some(&names[1])).unwrap();
    assert_eq!(disk.names().unwrap(), [names[1].clone()]);

    let too_much = Room {
        max_file: 5_000,
        ..room
    };
    let given_up = copied(too_much);
    assert_eq!(given_up.clipboard.content().err(), Some(Missing::FileFull));
}

#[test]
fn a_stored_clipboard_names_its_states() {
    let table = |names: &[&str], version| {
        let mut builder = StateTableBuilder::new(DataVersion(version));
        for (id, name) in (0..).zip(names) {
            let id = StateId::new(id).unwrap();
            let states = block_states(name, &[Fact::Solid], &[]);
            builder.add_block(name, id, id, states).unwrap();
        }
        Arc::new(builder.finish().unwrap())
    };
    let old = table(&["minecraft:air", "minecraft:stone", "minecraft:dirt"], 1);
    let new = table(&["minecraft:dirt", "minecraft:air", "minecraft:stone"], 2);
    let without = table(&["minecraft:dirt", "minecraft:air"], 2);
    let from = area([0, 0, 0], [2, 0, 0]);
    let mut world = SimWorld::new(0..=0, StateId::KEEP, SimClock::default());
    for (x, id) in (0..3).zip(old.states()) {
        world.set_state(BlockPos::new(x, 0, 0), id);
    }
    let held = copied(from, from.min(), &world, &old);
    let disk = SimDisk::default();
    let name = store(&held.clipboard, &Vault::new(disk.clone()), tables(&old));
    let held = open(disk.clone(), &name, tables(&new)).unwrap();
    let pasted = paste(&held, from.min(), &new, Filter::default());
    for (x, name) in (0..3).zip(["air", "stone", "dirt"]) {
        assert_eq!(pasted[&BlockPos::new(x, 0, 0)].0, new.parse(name).unwrap());
    }
    assert!(open(disk, &name, tables(&without)).is_err());
}

#[test]
fn a_stored_clipboard_of_an_older_version_is_upgraded() {
    let old = Arc::new(states_of(DataVersion(3000)));
    let from = area([0, 0, 0], [2, 0, 0]);
    let at = from.min();
    let mut world = mixed(&old, from, 1);
    let own = |more: &[(&str, i32)]| {
        let id = (Box::from("id"), Tag::String("minecraft:chest".to_owned()));
        let more = more.iter().map(|&(name, n)| (Box::from(name), Tag::Int(n)));
        EncodedCompound::new(&std::iter::once(id).chain(more).collect()).unwrap()
    };
    world.set_state(at, old.parse("chest").unwrap());
    let chest = BlockEntity {
        block: at.index(),
        data: own(&[]),
    };
    world.set_block_entity(at, chest);
    let held = copied(from, at, &world, &old);
    let disk = SimDisk::default();
    let name = store(&held.clipboard, &Vault::new(disk.clone()), tables(&old));
    let new = Arc::new(states());
    // Without anybody who knows the old version its data would come to harm.
    assert!(open(disk.clone(), &name, tables(&new)).is_err());
    let upgrading = Tables {
        upgrade: Some(Arc::new(Renaming::new(0))),
        ..tables(&new)
    };
    let held = open(disk, &name, upgrading).unwrap();
    let pasted = paste(&held, at, &new, Filter::default());
    let expected = (new.parse("chest").unwrap(), Some(own(&[("From", 3000)])));
    assert_eq!(pasted[&at], expected);
}

#[test]
fn a_clipboard_is_put_together_in_any_order_and_read_as_it_is_pasted() {
    let table = Arc::new(states());
    let (size, origin) = ([37, 20, 18], BlockPos::new(5, -2, 40));
    let whole = area([0, 0, 0], [36, 19, 17]);
    let world = mixed(&table, area([0, 0, 0], [47, 31, 31]), 3);
    let memory = Arc::new(Memory::new(1 << 30));
    let mut making = super::Making::new(size, origin, Arc::clone(&memory)).unwrap();
    let left_out = SectionPos::new(1, 0, 1);
    let mut all: Vec<_> = whole
        .chunks()
        .flat_map(|c| [c.section(0), c.section(1)])
        .collect();
    let mut rng = Rng::new(8);
    all.sort_by_cached_key(|_| rng.below(1 << 30));
    for at in all.into_iter().filter(|&at| at != left_out) {
        // What was there before leaves nothing behind.
        let stone = table.parse("stone").unwrap();
        making.put(at, &mut Section::uniform(stone)).unwrap();
        making
            .put(at, &mut world.section(at).unwrap().blocks.clone())
            .unwrap();
    }
    assert!(making.has(left_out) && !making.has(SectionPos::new(3, 0, 0)));
    let held = HeldClipboard::new(Arc::new(making.finish().unwrap()));
    let expected: HashMap<_, _> = blocks(whole)
        .filter(|at| at.section() != left_out)
        .map(|at| (at, world.state(at).unwrap()))
        .collect();
    let states_of = |pasted: Pasted| -> HashMap<_, _> {
        pasted
            .into_iter()
            .map(|(at, (state, _))| (at, state))
            .collect()
    };
    assert_eq!(
        states_of(paste(&held, origin, &table, Filter::default())),
        expected
    );
    let content = held.clipboard.content().unwrap();
    assert_eq!(content.blocks(), expected.len() as u64);
    assert_eq!(content.bytes(), memory.used());

    side_by_side(turns().into_iter().step_by(7), |turn| {
        let held = held.turned(turn);
        let mut read = HashMap::new();
        let reading = super::Read::new(&held, &table);
        let mut section = SectionContent::keep(0);
        for number in 0..reading.count() {
            let Some(at) = reading.section(number, &mut section).unwrap() else {
                continue;
            };
            let sent = Filled::of(&mut section.blocks);
            let got = sent.section(&table).unwrap();
            let there = BlockIndex::all().map(|block| (at.block(block), got.get(block)));
            read.extend(there.filter(|&(_, state)| state != StateId::KEEP));
        }
        // Its lowest corner lies at 0 0 0.
        let low = held.bounds_at(BlockPos::new(0, 0, 0)).min();
        let at = BlockPos::new(-low.x, -low.y, -low.z);
        assert_eq!(read, states_of(paste(&held, at, &table, Filter::default())));
    });
}

#[test]
fn what_is_given_or_comes_without_data_leaves_no_old_items() {
    let table = Arc::new(states());
    let chest = table.parse("chest").unwrap();
    let stone = table.parse("stone").unwrap();
    let mut world = SimWorld::new(-1..=1, stone, SimClock::default());
    let [same, kept, outside] = [[1, 1, 1], [2, 1, 1], [1, 9, 1]];
    let [same, kept, outside] = [same, kept, outside].map(|[x, y, z]| BlockPos::new(x, y, z));
    for (number, at) in (0..).zip([same, kept, outside]) {
        world.set_state(at, chest);
        world.set_block_entity(at, entity(at, number));
    }
    let mut section = Section::uniform(StateId::KEEP);
    section.set(same.index(), chest);
    section.set(outside.index(), chest);

    let mut making = super::Making::new([4, 4, 4], same, Arc::new(Memory::new(1 << 30))).unwrap();
    making.put(same.section(), &mut section.clone()).unwrap();
    let held = HeldClipboard::new(Arc::new(making.finish().unwrap()));
    let bounds = area([0, 0, 0], [3, 3, 3]);
    let pasted = Paste {
        tile: held.tile(&table, Filter::default()),
        corner: bounds.min(),
        bounds,
        biomes: false,
        shared: Arc::default(),
    };
    let given = Given::new(vec![(same.section(), section)], bounds);
    for operation in [Box::new(pasted) as Box<dyn BlockOperation>, Box::new(given)] {
        let mut world = world.clone();
        carry_out(Operation::Block(operation), &mut world);
        assert_ne!(data_at(&world, same), Some(data(0)));
        assert_eq!(data_at(&world, kept), Some(data(1)));
        assert_eq!(data_at(&world, outside), Some(data(2)));
        assert_eq!(world.state(same), Some(chest));
    }
}
