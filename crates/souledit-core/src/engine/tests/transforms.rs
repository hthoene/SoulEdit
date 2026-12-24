//! Edits whose changes land somewhere else.

use super::*;
use crate::common::context::Context;
use crate::common::slant::Pose;
use crate::common::state::Axis;
use crate::transform;

/// What is changed: a box over the edges of several chunks.
const MIN: [i32; 3] = [-9, 9, -21];
const MAX: [i32; 3] = [28, 30, 19];
const CENTER: BlockPos = BlockPos::new(5, 20, 3);

fn context() -> Context {
    let mut context = landscape(3).1;
    context.area = area(MIN, MAX);
    context.origin = Some(CENTER);
    context
}

/// Replaces dirt with a pattern, moved by a transform.
fn replace(pattern: &str, by: &str) -> Operation {
    let context = context();
    let operation = Operation::Block(Box::new(Fill {
        shape: Arc::new(area(MIN, MAX)),
        mask: Some(crate::mask::parse("dirt", &context).unwrap()),
        pattern: pattern::parse(pattern, &context).unwrap(),
        shared: Arc::clone(&context.shared),
    }));
    if by.is_empty() {
        return operation;
    }
    let plan = transform::parse(by, &context).unwrap();
    operation.relocated(&plan, &(0..=63)).unwrap()
}

/// A world with dirt here and there.
fn world<const SMALL: bool>(workers: usize) -> Simulation<SMALL> {
    let mut sim = Simulation::<SMALL>::new(workers, 5);
    let mut rng = Rng::new(9);
    for at in blocks(area(MIN, MAX).grown(3)) {
        if rng.below(3) == 0 {
            sim.world.set_state(at, id("dirt"));
        }
    }
    sim
}

/// The world after an edit.
fn edited<const SMALL: bool>(workers: usize, operation: Operation) -> SimWorld {
    let mut sim = world::<SMALL>(workers);
    sim.submit(1, Urgency::Bulk, operation);
    assert_eq!(sim.finish()[0].summary.end, End::Done);
    sim.world
}

/// Everything that a transform of these tests can reach.
const AROUND: ([i32; 3], [i32; 3]) = ([-80, 0, -80], [95, 63, 95]);

fn around() -> impl Iterator<Item = BlockPos> {
    blocks(area(AROUND.0, AROUND.1))
}

#[track_caller]
fn same(one: &SimWorld, two: &SimWorld, what: &str) {
    for chunk in area(AROUND.0, AROUND.1).chunks() {
        for at in HEIGHTS.map(|y| chunk.section(y)) {
            let [one, two] = [one, two].map(|world| &world.section(at).unwrap().blocks);
            assert!(one == two, "{what} in {at:?}");
        }
    }
}

/// Compares with going block by block: `source` is where a block comes from, `turned` what it becomes.
#[track_caller]
fn check(by: &str, source: impl Fn([i32; 3]) -> [i32; 3], turned: impl Fn(StateId) -> StateId) {
    const PATTERN: &str = "sand,oak_stairs[facing=east],spruce_stairs[facing=west]";
    let old = world::<false>(1).world;
    let straight = edited::<false>(1, replace(PATTERN, ""));
    let mut expected = old.clone();
    for at in around() {
        let away = [at.x - CENTER.x, at.y - CENTER.y, at.z - CENTER.z];
        let from = CENTER.offset(source(away));
        if area(MIN, MAX).contains(from) && old.state(from) == Some(id("dirt")) {
            expected.set_state(at, turned(straight.state(from).unwrap()));
        }
    }
    let moved = edited::<false>(8, replace(PATTERN, by));
    same(&moved, &expected, by);
}

#[test]
fn an_offset_moves_the_result() {
    for by in [[0, 5, 0], [17, -3, -40], [0, 0, 0]] {
        let [x, y, z] = by;
        check(
            &format!("#offset[{x}][{y}][{z}]"),
            |at| [at[0] - x, at[1] - y, at[2] - z],
            |state| state,
        );
    }
    check(
        "#offset[1][2][3][#offset[4][0][-9]] & #offset[-6][0][0]",
        |at| [at[0] + 1, at[1] - 2, at[2] + 6],
        |state| state,
    );
}

#[test]
fn turned_and_scaled_edits_have_no_gaps() {
    for degrees in [90, 180, -90] {
        let back = Pose::around(Axis::Y, -f64::from(degrees));
        check(
            &format!("#rotate[0][{degrees}][0]"),
            |at| back.offset(at),
            |state| STATES.posed(state, &Pose::around(Axis::Y, degrees.into())),
        );
    }
    #[allow(clippy::cast_possible_truncation, reason = "small numbers")]
    let scaled = |at: i32, by: f64| (f64::from(at) / by + 0.5).floor() as i32;
    for [x, y, z] in [[2.0, 1.0, 1.5], [0.4, 1.25, 1.0]] {
        check(
            &format!("#scale[{x}][{y}][{z}]"),
            |at| [scaled(at[0], x), scaled(at[1], y), scaled(at[2], z)],
            |state| state,
        );
    }
}

#[test]
fn the_number_of_workers_changes_nothing() {
    let old = world::<false>(1).world;
    for by in [
        "#spread[3][2][20]",
        "#rotate[10][33][0]",
        "#scale[1.7][0.6][2]",
        "#offset[0][9][0],#spread[4][4][4]",
        "30%#rotate[0][45][0]&#offset[3][3][3],70%#scale[2][1][1]",
        "#linear[#offset[0][20][0],2%#offset[0][0][0]]",
        "#linear3d[#spread[2][2][2],#offset[1][1][1]][3][#pattern[stone,glass]]",
        "#spread[40][3][30][#pattern[red_wool,#existing]]",
    ] {
        let one = edited::<false>(1, replace("sand", by));
        same(&edited::<false>(8, replace("sand", by)), &one, by);
        same(&edited::<true>(1, replace("sand", by)), &one, by);
        let changed = blocks(area(MIN, MAX)).filter(|&at| one.state(at) != old.state(at));
        assert!(changed.count() > 1000, "{by}");
    }
}

#[test]
fn blocks_spread_only_as_far_as_they_may() {
    let old = world::<false>(1).world;
    let new = edited::<false>(4, replace("sand", "#spread[2][0][5]"));
    let sources = blocks(area(MIN, MAX)).filter(|&at| old.state(at) == Some(id("dirt")));
    let sources: std::collections::HashSet<_> = sources.collect();
    let mut placed = 0;
    let near = blocks(area(MIN, MAX).grown(6));
    for at in near.filter(|&at| new.state(at) == Some(id("sand"))) {
        placed += 1;
        let from = area([at.x - 2, at.y, at.z - 5], [at.x + 2, at.y, at.z + 5]);
        assert!(blocks(from).any(|from| sources.contains(&from)), "{at:?}");
    }
    // Some land on the same block.
    assert!(placed > sources.len() / 2 && placed < sources.len());
}

#[test]
fn only_what_is_placed_becomes_the_pattern() {
    let moved = edited::<false>(2, replace("sand", "#offset[0][1][0][#pattern[glass]]"));
    let old = world::<false>(1).world;
    let mut expected = old.clone();
    for from in blocks(area(MIN, MAX)).filter(|&at| old.state(at) == Some(id("dirt"))) {
        expected.set_state(from.offset([0, 1, 0]), id("glass"));
    }
    same(&moved, &expected, "#pattern");
}

#[test]
fn data_goes_along_and_items_are_never_there_twice() {
    let at = BlockPos::new(4, 20, 3);
    let run = |by: &str| {
        let mut sim = Sim::new(2, 1);
        let (from, shape) = (BlockPos::new(4, 40, 3), area([4, 20, 3], [4, 20, 3]));
        sim.world.set_state(from, id("chest"));
        let items = Compound::from_iter([(Box::from("Items"), Tag::Int(7))]);
        let data = EncodedCompound::new(&items).unwrap();
        let block = from.index();
        sim.world
            .set_block_entity(from, BlockEntity { block, data });
        // Takes the block with its data from above.
        let context = context();
        let pattern = pattern::parse("#offset[0][20][0][#existing]", &context).unwrap();
        let operation = Operation::Block(Box::new(Fill {
            shape: Arc::new(shape),
            mask: None,
            pattern,
            shared: Arc::clone(&context.shared),
        }));
        let plan = transform::parse(by, &context).unwrap();
        let operation = operation.relocated(&plan, &(0..=63)).unwrap();
        sim.submit(1, Urgency::Bulk, operation);
        sim.finish();
        let around = area([-20, 0, -20], [40, 35, 40]);
        let chests: Vec<_> = blocks(around)
            .filter(|&at| sim.world.state(at) == Some(id("chest")))
            .collect();
        let with_items = chests.iter().filter(|at| {
            let entities = &sim.world.section(at.section()).unwrap().block_entities;
            let mut own = entities.iter().filter(|e| e.block == at.index());
            own.any(|e| {
                !e.data
                    .decode(crate::common::nbt::Limits::of_bytes(1 << 20))
                    .unwrap()
                    .is_empty()
            })
        });
        (chests.clone(), with_items.count())
    };
    let [x, y, z] = [at.x, at.y, at.z];
    let up = BlockPos::new(x, y + 9, z);
    assert_eq!(run("#offset[0][9][0]"), (vec![up], 1));
    assert_eq!(run("#scale[3][3][3]").1, 1);
    assert_eq!(run("#scale[3][3][3]").0.len(), 1);
    assert_eq!(run("#rotate[0][30][0]").1, 1);
}

#[test]
fn what_a_search_finds_is_moved() {
    let (context, bounds) = (context(), area(MIN, MAX));
    let deform = crate::op::Deform {
        shape: Arc::new(bounds),
        formula: crate::expr::Formula::parse("y-=1", crate::expr::Space::WORLD, &[], &context)
            .unwrap(),
        world: area([-1000, 0, -1000], [1000, 63, 1000]),
        air: id("air"),
    };
    let plan = transform::parse("#offset[0][25][0]", &context).unwrap();
    let operation = deform.into_operation();
    assert!(matches!(operation, Operation::Search(_)));
    let operation = operation.relocated(&plan, &(0..=63)).unwrap();
    let old = world::<false>(1).world;
    let new = edited::<false>(3, operation);
    let mut expected = old.clone();
    for from in blocks(bounds) {
        let state = old.state(from.offset([0, -1, 0])).unwrap();
        expected.set_state(from.offset([0, 25, 0]), state);
    }
    same(&new, &expected, "a search");
}

#[test]
fn too_much_to_read_at_once_is_refused() {
    let context = context();
    let huge = |by: &str| {
        let plan = transform::parse(by, &context).unwrap();
        fill(area([0, 0, 0], [9000, 63, 9000]), None, "sand")
            .relocated(&plan, &(0..=63))
            .is_ok()
    };
    assert!(huge("#offset[128][0][0]") && huge("#spread[9][9][9]"));
    assert!(!huge("#rotate[0][45][0]"));
}
