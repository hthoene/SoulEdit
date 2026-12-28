//! The commands of the region, with most of their edits carried out in a simulated world.

use souledit_core::common::nbt::{Compound, EncodedCompound, Tag};
use souledit_core::common::pos::{BlockBox, BlockIndex, BlockPos, SectionPos};
use souledit_core::common::section::{BlockEntity, SectionContent};
use souledit_core::common::shape::{Selection, SelectionKind};
use souledit_core::engine::{End, Summary, Updates};
use souledit_core::op::{Operation, Trouble};
use souledit_core::sim::{SimClock, SimWorld, states};
use souledit_core::world::OldWorld;

use crate::limits::UNRESTRICTED;
use crate::testing::world::{self, WORLD, at, block, empty, put, run};
use crate::testing::{Server, english};

fn select(server: &Server, corners: [Option<[i32; 3]>; 2]) {
    let session = server.state.sessions.get(server.sender);
    session.change(|session| {
        let selection = session.selections.of("minecraft:overworld");
        let [first, second] = corners.map(|corner| corner.map(|[x, y, z]| BlockPos::new(x, y, z)));
        if let Some(at) = first {
            selection.first(at);
        }
        if let Some(at) = second {
            selection.second(at, 20).unwrap();
        }
    });
}

#[test]
fn nothing_happens_without_a_selection_that_may_be_edited() {
    let mut server = Server::new("no-region");
    server.denied.push(UNRESTRICTED);
    let answer = |server: &Server| server.type_line("//set stone").join(" ");
    assert!(answer(&server).contains("//wand"));
    select(&server, [Some([0, 0, 0]), None]);
    assert!(answer(&server).contains("//pos2"));
    select(&server, [Some([0, 0, 0]), Some([999, 99, 999])]);
    assert!(answer(&server).contains("100,000,000"));
    select(&server, [Some([0, 400, 0]), Some([9, 999, 9])]);
    assert!(answer(&server).contains("above or below"));
    select(&server, [Some([0, 0, 0]), Some([30_000_000, 0, 0])]);
    assert!(answer(&server).contains("30,000,000"));
    select(&server, [Some([0, 0, 0]), Some([9, 9, 9])]);
    server.type_line("//world the_nether");
    assert!(answer(&server).contains("//wand"));
    server.type_line("//world");
    server.waiting = 10;
    assert!(answer(&server).contains("//cancel"));
    assert!(server.type_line("//set stoone")[1].contains("stoone"));
    assert!(server.edits.borrow().is_empty());
}

#[test]
fn an_update_changes_nothing_by_itself_and_tells_what_it_did() {
    let server = Server::new("update");
    select(&server, [Some([1, 300, 1]), Some([3, 330, 3])]);
    server.type_line("//limit 100");
    assert!(server.type_line("//update lighting").len() > 1);
    server.type_line("//update");
    let edit = server.edits.take().remove(0);
    assert!(edit.outside && edit.recording.is_none() && edit.limit == Some(100));
    assert!(matches!(edit.updates, Some(Updates::Within(_))));
    let mut world = world::empty();
    assert_eq!(
        world::carry_out(edit, &mut world),
        [
            "0 blocks updated in 0.1 s.",
            "//undo does not take back what they have changed.",
            "What lies above or below the world was left out.",
        ]
    );
}

#[test]
fn light_is_computed_anew_for_loaded_and_saved_chunks_alone() {
    let mut server = Server::new("fixlighting");
    select(&server, [Some([1, 0, 1]), Some([20, 30, 3])]);
    server.type_line("//fixlighting");
    let edit = server.edits.take().remove(0);
    assert!(!edit.generate && edit.recording.is_none());
    assert!(matches!(edit.updates, Some(Updates::Light(_))));
    let summary = Summary {
        updated: 2,
        not_loaded: 1,
        ..world::summary(End::Done, 0)
    };
    let told: Vec<_> = edit
        .tell
        .unwrap()
        .about(&summary)
        .iter()
        .map(english)
        .collect();
    assert_eq!(
        told,
        [
            "The server now computes the light of 2 chunks anew. It does not say when that is done.",
            "1 chunk was left out. It was never generated or could not be loaded.",
        ]
    );
    server.denied.push("souledit.region.fixlighting");
    server.type_line("//fixlighting");
    assert!(server.edits.borrow().is_empty());
}

#[test]
fn the_edit_does_what_was_typed() {
    let table = states();
    let state = |name| table.block(table.find(name).unwrap()).default_state();
    let (dirt, air) = (state("dirt"), state("air"));
    let mut world = SimWorld::new(-4..=19, state("stone"), SimClock::default());
    for (x, state) in [(1, dirt), (2, dirt), (3, air)] {
        world.set_state(BlockPos::new(x, 310, 1), state);
    }
    for (line, changed) in [
        ("//set dirt", 180),
        ("//replace dirt", 179),
        ("//replace stone dirt -f", 177),
        ("//re air dirt", 1),
        ("//rep sand dirt", 0),
    ] {
        let server = Server::new("edit");
        select(&server, [Some([1, 300, 1]), Some([3, 330, 3])]);
        assert_eq!(server.type_line(line), [""; 0], "{line}");
        let edits = server.edits.borrow();
        let [edit] = &edits[..] else { unreachable!() };
        assert!(edit.outside && edit.limit.is_none());
        let Operation::Block(operation) = &edit.operation else {
            unreachable!()
        };
        let mut found = 0;
        for y in operation.bounds().section_heights() {
            let mut new = SectionContent::keep(y);
            operation.compute(SectionPos::new(0, y, 0), &world, &mut new);
            found += BlockIndex::all()
                .filter(|&at| new.blocks.get(at) == dirt)
                .count();
        }
        assert_eq!(found, changed, "{line}");
    }
}

/// Where a block of this kind lies in a box, as `x y z`.
fn places(world: &SimWorld, kind: &str, min: [i32; 3], max: [i32; 3]) -> Vec<[i32; 3]> {
    let mut places = Vec::new();
    for y in min[1]..=max[1] {
        for z in min[2]..=max[2] {
            for x in min[0]..=max[0] {
                if at(world, [x, y, z]).starts_with(kind) {
                    places.push([x, y, z]);
                }
            }
        }
    }
    places
}

/// The selected blocks as a box.
fn selected(server: &Server) -> BlockBox {
    let session = server.state.sessions.get(server.sender);
    session.with(|s| s.selections.shape(WORLD).unwrap().bounds())
}

fn chest(world: &mut SimWorld, place: [i32; 3], number: i32) {
    put(world, place, "chest[facing=north]");
    let data = Compound::from_iter([(Box::from("Items"), Tag::Int(number))]);
    let data = EncodedCompound::new(&data).unwrap();
    let place = block(place);
    let entity = BlockEntity {
        block: place.index(),
        data,
    };
    world.set_block_entity(place, entity);
}

/// The chests of a world with the numbers in them.
fn chests(world: &SimWorld, places: &[[i32; 3]]) -> Vec<Option<i32>> {
    let number = |place: &[i32; 3]| {
        let place = block(*place);
        let section = world.section(place.section()).unwrap();
        let mut entities = section.block_entities.iter();
        let entity = entities.find(|entity| entity.block == place.index())?;
        (0..100).find(|&number| {
            let data = Compound::from_iter([(Box::from("Items"), Tag::Int(number))]);
            EncodedCompound::new(&data).unwrap() == entity.data
        })
    };
    places.iter().map(number).collect()
}

#[test]
fn walls_have_no_floor_and_faces_are_those_of_the_box() {
    for kind in [SelectionKind::Cuboid, SelectionKind::Cylinder] {
        for line in ["//walls stone", "//faces stone", "//outline stone"] {
            let server = Server::new("walls");
            let mut world = empty();
            world::select(&server, [14, 62, -3], [18, 66, 1]);
            let session = server.state.sessions.get(server.sender);
            session.change(|s| {
                let selection = s.selections.of(WORLD);
                *selection = selection.converted(kind);
            });
            let shape = session.with(|s| s.selections.shape(WORLD).unwrap());
            let bounds = shape.bounds();
            let [min, max] = [bounds.min(), bounds.max()].map(|at| [at.x, at.y, at.z]);
            let inside = |at: i32, axis: usize| min[axis] < at && at < max[axis];
            let holds = |[x, y, z]: [i32; 3]| {
                let at = BlockPos::new(x, y, z);
                shape.blocks_in(at.section()).contains(at.index())
            };
            let is_side = |[x, y, z]: [i32; 3]| {
                if line.starts_with("//walls") {
                    let beside = [[x - 1, y, z], [x + 1, y, z], [x, y, z - 1], [x, y, z + 1]];
                    holds([x, y, z]) && !beside.into_iter().all(holds)
                } else {
                    !(inside(x, 0) && inside(y, 1) && inside(z, 2))
                }
            };
            run(&server, &mut world, line);
            let mut expected = places(&empty(), "air", min, max);
            expected.retain(|&at| is_side(at));
            assert_eq!(places(&world, "stone", min, max), expected, "{line}");
            let around = places(&world, "stone", [12, 60, -5], [21, 68, 3]);
            assert_eq!(around, expected);
        }
    }
    // Where the world cuts the selection off there is no side.
    let server = Server::new("faces-outside");
    let mut world = empty();
    world::select(&server, [0, 317, 0], [2, 330, 2]);
    run(&server, &mut world, "//faces stone");
    assert_eq!(at(&world, [1, 319, 1]), "air");
}

#[test]
fn an_overlay_covers_the_highest_block_where_there_is_air() {
    let server = Server::new("overlay");
    let mut world = empty();
    // From west to east: a hill, a cave, nothing, one that is covered, one up to the top of the
    // selection and one below it.
    for [x, y] in [[0, 14], [0, 15], [1, 12], [1, 14], [3, 13], [4, 16], [5, 9]] {
        put(&mut world, [x, y, 0], "stone");
    }
    put(&mut world, [3, 14, 0], "water[level=0]");
    put(&mut world, [6, 16, 0], "stone");
    put(&mut world, [6, 17, 0], "dirt");
    world::select(&server, [0, 10, 0], [6, 16, 0]);
    let told = run(&server, &mut world, "//overlay sand");
    assert!(told[0].starts_with("4 blocks changed"), "{told:?}");
    let covered = [[1, 15, 0], [3, 15, 0], [0, 16, 0], [4, 17, 0]];
    assert_eq!(places(&world, "sand", [0, 0, 0], [6, 20, 0]), covered);

    put(&mut world, [0, 319, 5], "stone");
    world::select(&server, [0, 300, 5], [0, 319, 5]);
    let told = run(&server, &mut world, "//overlay sand");
    assert!(told[0].starts_with("0 blocks changed"), "{told:?}");
}

#[test]
fn a_move_takes_chests_along_over_itself_and_chunk_borders() {
    let server = Server::new("move");
    let mut world = empty();
    let row: Vec<_> = (10..15).map(|x| [x, 64, -5]).collect();
    for (number, &place) in (1..).zip(&row) {
        chest(&mut world, place, number);
    }
    put(&mut world, [12, 64, -5], "air");
    world::select(&server, [10, 64, -5], [14, 64, -5]);
    let told = run(&server, &mut world, "//move 3 east stone -se");
    assert_eq!(told.len(), 1, "there are no entities: {told:?}");
    assert_eq!(selected(&server).min(), block([13, 64, -5]));
    let all: Vec<_> = (10..18).map(|x| [x, 64, -5]).collect();
    let numbers = [None, None, None, Some(1), Some(2), None, Some(4), Some(5)];
    assert_eq!(chests(&world, &all), numbers);
    assert_eq!(places(&world, "stone", all[0], all[7]), all[..3]);
    assert_eq!(at(&world, [15, 64, -5]), "air");

    // Without -a air moves along too; with it, the target keeps its blocks. The player looks south.
    put(&mut world, [15, 64, -4], "dirt");
    run(&server, &mut world, "//move -a");
    assert_eq!(at(&world, [15, 64, -4]), "dirt");
    let moved: Vec<_> = (13..18).map(|x| [x, 64, -4]).collect();
    assert_eq!(chests(&world, &moved), numbers[3..]);
    assert_eq!(chests(&world, &all), [None; 8]);
    assert_eq!(places(&world, "chest", [0, 60, -9], [30, 68, 9]).len(), 4);
}

#[test]
fn a_mask_decides_what_moves() {
    for (flags, expected) in [
        ("", ["sand", "dirt", "sand", "stone", "air", "stone"]),
        (
            " -a",
            ["sand", "dirt", "sand", "stone", "red_wool", "stone"],
        ),
    ] {
        let server = Server::new("move-mask");
        let mut world = empty();
        for (x, state) in (0..).zip(["stone", "dirt", "stone", "air", "red_wool"]) {
            put(&mut world, [x, 5, 0], state);
        }
        world::select(&server, [0, 5, 0], [2, 5, 0]);
        run(
            &server,
            &mut world,
            &format!("//move 3,0,0 sand -m stone{flags}"),
        );
        let row = [0, 1, 2, 3, 4, 5].map(|x| at(&world, [x, 5, 0]));
        assert_eq!(row, expected, "{flags}");
    }
}

#[test]
fn a_stack_repeats_the_selection_side_by_side_or_block_by_block() {
    let server = Server::new("stack");
    let mut world = empty();
    chest(&mut world, [0, 5, 0], 7);
    put(&mut world, [1, 6, 0], "stone");
    world::select(&server, [0, 5, 0], [1, 6, 1]);
    run(&server, &mut world, "//stack 9 east -s");
    let row: Vec<_> = (0..11).map(|n| [n * 2, 5, 0]).collect();
    assert_eq!(places(&world, "chest", [-3, 0, -3], [30, 9, 3]), row[..10]);
    let mut numbers = vec![Some(7); 10];
    numbers.push(None);
    assert_eq!(chests(&world, &row), numbers);
    assert_eq!(places(&world, "stone", [0, 6, 0], [30, 6, 0]).len(), 10);
    assert_eq!(selected(&server).min(), block([18, 5, 0]));

    // Later copies win, also with their air.
    world::select(&server, [0, 5, 0], [1, 6, 1]);
    run(&server, &mut world, "//stack 3 0,20,1 -r");
    let ways = [[0, 25, 1], [0, 45, 2], [0, 65, 3]];
    assert_eq!(chests(&world, &ways), [Some(7); 3]);
    run(&server, &mut world, "//stack 2 0,0,1 -r");
    assert_eq!(
        places(&world, "chest", [0, 5, 0], [0, 5, 9]),
        [[0, 5, 0], [0, 5, 1], [0, 5, 2]]
    );
    assert_eq!(at(&world, [1, 6, 1]), "stone");
    put(&mut world, [0, 5, 1], "air");
    put(&mut world, [0, 5, 2], "dirt");
    run(&server, &mut world, "//stack 0,0,1 -r");
    assert_eq!(at(&world, [0, 5, 2]), "air");

    world::select(&server, [0, 5, 0], [1, 6, 1]);
    run(&server, &mut world, "//stack 2 10,0,-10");
    assert_eq!(chests(&world, &[[20, 5, -20], [40, 5, -40]]), [Some(7); 2]);
}

#[test]
fn what_cannot_be_moved_is_explained() {
    let mut server = Server::new("move-errors");
    world::select(&server, [0, 5, 0], [9, 9, 9]);
    for (line, why) in [
        ("//stack 0", "from 1 to"),
        ("//move -1", "from 1 to"),
        ("//move 5 sideways", "sideways"),
        ("//move 30000000 east", "30,000,000"),
        ("//stack 60000000 2147483647,0,0", "30,000,000"),
        ("//move 400 up", "above or below"),
    ] {
        let told = server.type_line(line).join(" ");
        assert!(told.contains(why), "{line}: {told}");
    }
    server.configure("limits.default.max-volume = 5000");
    server.denied.push(UNRESTRICTED);
    assert!(server.type_line("//stack 11 1,0,0 -r")[0].contains("5,500"));
    assert_eq!(server.type_line("//stack 10 100,0,100 -r"), [""; 0]);
    server.edits.take();
    let session = server.state.sessions.get(server.sender);
    session.change(|s| *s.selections.of(WORLD) = Selection::new(SelectionKind::Fuzzy));
    assert_eq!(server.type_line("//move").len(), 1);
    assert!(server.edits.borrow().is_empty());

    for command in [
        "walls stone",
        "faces stone",
        "overlay stone",
        "lay stone",
        "center stone",
        "naturalize",
        "snowsmooth",
        "hollow",
        "line stone",
        "curve stone",
        "deform x+=1",
        "forest",
        "flora",
        "fall",
        "revolve 3",
        "move",
        "stack",
    ] {
        let name = command.split(' ').next().unwrap();
        let mut server = Server::new("region-permissions");
        world::select(&server, [0, 5, 0], [9, 9, 9]);
        let node = format!("souledit.region.{name}");
        server.denied.push(node.leak());
        assert_eq!(server.type_line(&format!("//{command}")).len(), 1);
        assert!(server.edits.borrow().is_empty(), "{name}");
    }
}

/// Selects points in order as a convex shape.
fn select_points(server: &Server, points: &[[i32; 3]]) {
    let session = server.state.sessions.get(server.sender);
    session.change(|session| {
        let mut selection = Selection::new(SelectionKind::Convex);
        selection.first(block(points[0]));
        for &point in &points[1..] {
            selection.second(block(point), 20).unwrap();
        }
        *session.selections.of(WORLD) = selection;
    });
}

#[test]
fn the_middle_has_one_or_two_blocks_along_each_axis() {
    let server = Server::new("center");
    let mut world = empty();
    world::select(&server, [0, 10, 0], [4, 13, 5]);
    run(&server, &mut world, "//center stone");
    let middle = [[2, 11, 2], [2, 11, 3], [2, 12, 2], [2, 12, 3]];
    assert_eq!(places(&world, "stone", [-2, 8, -2], [8, 16, 8]), middle);
}

#[test]
fn lay_replaces_the_highest_block() {
    let server = Server::new("lay");
    let mut world = empty();
    for [x, y] in [[0, 14], [0, 15], [1, 12], [3, 16], [3, 17], [4, 9]] {
        put(&mut world, [x, y, 0], "stone");
    }
    world::select(&server, [0, 10, 0], [4, 16, 0]);
    run(&server, &mut world, "//lay sand");
    let sand = [[1, 12, 0], [0, 15, 0], [3, 16, 0]];
    assert_eq!(places(&world, "sand", [0, 0, 0], [6, 20, 0]), sand);
}

#[test]
fn ground_becomes_grass_dirt_and_stone() {
    let server = Server::new("naturalize");
    let mut world = empty();
    for x in 0..3 {
        for y in 0..=20 {
            put(&mut world, [x, y, 0], "stone");
        }
    }
    put(&mut world, [0, 18, 0], "red_wool");
    put(&mut world, [0, 5, 0], "dirt");
    put(&mut world, [1, 21, 0], "water[level=0]");
    put(&mut world, [2, 21, 0], "poppy");
    let column = |world: &SimWorld, x| {
        let rows = (15..=20).rev().map(|y| at(world, [x, y, 0]));
        rows.collect::<Vec<_>>().join(" ")
    };
    world::select(&server, [0, 4, 0], [2, 25, 0]);
    run(&server, &mut world, "//naturalize");
    let grass = "grass_block[snowy=false]";
    assert_eq!(
        column(&world, 0),
        format!("{grass} dirt red_wool dirt stone stone")
    );
    assert_eq!(column(&world, 1), "dirt dirt dirt dirt stone stone");
    assert_eq!(
        column(&world, 2),
        format!("{grass} dirt dirt dirt stone stone")
    );
    assert_eq!(at(&world, [0, 5, 0]), "stone");

    server.configure("naturalize.ground = [\"red_wool\"]");
    run(&server, &mut world, "//naturalize");
    assert_eq!(at(&world, [0, 18, 0]), "dirt");
    assert_eq!(at(&world, [0, 20, 0]), grass);
    server.configure("naturalize.ground = [\"#mod:rock\"]");
    let told = run(&server, &mut world, "//naturalize");
    assert!(told[0].contains("#mod:rock"), "{told:?}");

    server.configure("naturalize = { soil-depth = 1, stone = 'red_wool' }");
    run(&server, &mut world, "//naturalize");
    assert_eq!(
        column(&world, 2),
        format!("{grass} dirt red_wool red_wool red_wool red_wool")
    );
}

#[test]
fn snow_lies_on_smooth_ground() {
    let server = Server::new("snowsmooth");
    for (line, expected) in [
        ("//snowsmooth", ["stone", "snow_block", "snow[layers=1]"]),
        ("//snowsmooth 3 -l 0", ["stone", "stone", "snow[layers=1]"]),
        (
            "//snowsmooth -l 2 -m stone",
            ["snow_block", "snow_block", "snow[layers=1]"],
        ),
    ] {
        let mut world = empty();
        for (x, z) in (0..6).flat_map(|x| (0..6).map(move |z| (x, z))) {
            for y in 0..=20 {
                put(&mut world, [x, y, z], "stone");
            }
        }
        world::select(&server, [0, 10, 0], [5, 30, 5]);
        run(&server, &mut world, line);
        let column = [19, 20, 21].map(|y| at(&world, [2, y, 2]));
        assert_eq!(column, expected, "{line}");
    }
}

#[test]
fn a_shell_stays_of_what_is_hollowed_out() {
    let server = Server::new("hollow");
    for (line, left, filled) in [
        ("//hollow", 98, 0),
        ("//hollow 0 dirt", 98, 27),
        ("//hollow 2 dirt", 124, 1),
        ("//hollow 5 dirt", 125, 0),
    ] {
        let mut world = empty();
        world::select(&server, [14, 14, 14], [18, 18, 18]);
        run(&server, &mut world, "//set stone");
        world::select(&server, [10, 10, 10], [20, 20, 20]);
        run(&server, &mut world, line);
        let count = |kind| places(&world, kind, [9, 9, 9], [21, 21, 21]).len();
        assert_eq!((count("stone"), count("dirt")), (left, filled), "{line}");
    }
}

#[test]
fn lines_and_curves_go_through_the_points_of_the_selection() {
    let server = Server::new("line");
    let mut world = empty();
    // From the first point to the second, which are not the corners of the box.
    select(&server, [Some([0, 14, 0]), Some([4, 10, 0])]);
    run(&server, &mut world, "//line stone");
    let line: Vec<_> = (0..5).map(|n| [4 - n, 10 + n, 0]).collect();
    assert_eq!(places(&world, "stone", [-2, 5, -2], [8, 20, 2]), line);
    run(&server, &mut world, "//line dirt 1 -h");
    assert_eq!(places(&world, "stone", [-2, 5, -2], [8, 20, 2]), line);
    assert!(places(&world, "dirt", [-2, 5, -2], [8, 20, 2]).len() > 5);
    assert!(server.type_line("//curve stone")[0].contains("//sel convex"));

    let points = [[0, 40, 0], [10, 40, 0], [10, 40, 10]];
    select_points(&server, &points);
    run(&server, &mut world, "//line red_wool");
    let wool = places(&world, "red_wool", [-5, 35, -5], [20, 45, 20]);
    assert!(wool.len() == 21 && points.iter().all(|point| wool.contains(point)));
    run(&server, &mut world, "//curve sand");
    let sand = places(&world, "sand", [-5, 35, -5], [20, 45, 20]);
    assert!(points.iter().all(|point| sand.contains(point)));
    assert!(sand.iter().any(|place| !wool.contains(place)));

    select_points(&server, &points[..1]);
    assert_eq!(server.type_line("//curve stone").len(), 1);
    let session = server.state.sessions.get(server.sender);
    session.change(|s| {
        let mut sphere = Selection::new(SelectionKind::Sphere);
        sphere.first(block([0, 5, 0]));
        sphere.second(block([3, 5, 0]), 20).unwrap();
        *s.selections.of(WORLD) = sphere;
    });
    assert!(server.type_line("//line stone")[0].contains("cuboid"));
    assert!(server.edits.borrow().is_empty());
}

#[test]
fn a_formula_moves_blocks_from_the_world_or_the_clipboard() {
    let server = Server::new("deform");
    let mut world = empty();
    for (number, x) in (1..).zip(0..5) {
        chest(&mut world, [x, 10, 0], number);
    }
    // One block to the east, seen from the world, from the player and from the middle.
    world::select(&server, [1, 10, 0], [5, 10, 0]);
    let row: Vec<_> = (0..9).map(|x| [x, 10, 0]).collect();
    for line in ["-r x-=1", "-o x-=1", "-c x-=1", "x=-x"] {
        run(&server, &mut world, &format!("//deform {line}"));
    }
    let numbers = chests(&world, &row);
    assert_eq!(numbers[0], Some(1));
    assert_eq!(numbers[1..6], [Some(3), Some(2), Some(1), Some(1), Some(1)]);
    assert_eq!(numbers[6..], [None; 3]);

    run(&server, &mut world, "//copy");
    world::select(&server, [1, 30, 0], [5, 30, 0]);
    run(&server, &mut world, "//deform -l x=-x");
    let above: Vec<_> = (1..6).map(|x| [x, 30, 0]).collect();
    let expected = [Some(1), Some(1), Some(1), Some(2), Some(3)];
    assert_eq!(chests(&world, &above), expected);
    for (line, why) in [("//deform -rc x=1", "Only one"), ("//deform y+=", "← here")] {
        let told = server.type_line(line).join(" ");
        assert!(told.contains(why), "{line}: {told}");
    }
    assert!(server.edits.borrow().is_empty());
}

#[test]
fn trees_and_plants_grow_on_their_ground() {
    let server = Server::new("nature");
    let mut world = empty();
    world::select(&server, [0, 10, 0], [19, 10, 9]);
    run(&server, &mut world, "//set grass_block");
    world::select(&server, [10, 10, 0], [19, 10, 9]);
    run(&server, &mut world, "//set sand");
    world::select(&server, [0, 5, 0], [19, 10, 9]);
    let told = run(&server, &mut world, "//flora 100");
    let count = |world: &SimWorld, kind| places(world, kind, [0, 11, 0], [19, 11, 9]).len();
    let [grass, poppies, cactuses, bushes] =
        ["short_grass", "poppy", "cactus", "dead_bush"].map(|kind| count(&world, kind));
    assert!(told[0].starts_with(&format!("{} blocks", grass + poppies + cactuses + bushes)));
    assert!(grass + poppies == 100 && grass > poppies && poppies > 0);
    assert!(cactuses > 0 && bushes > cactuses);

    world::select(&server, [0, 11, 0], [19, 12, 9]);
    run(&server, &mut world, "//set air");
    world::select(&server, [0, 5, 0], [19, 10, 9]);
    let told = run(&server, &mut world, "//forest oak 30");
    let trees = count(&world, "oak_log");
    assert!((10..60).contains(&trees));
    assert_eq!(told[1], format!("Trees: {trees}"));
    for line in ["//forest tulip", "//forest oak 101"] {
        assert!(!server.type_line(line).is_empty() && server.edits.borrow().is_empty());
    }
}

#[test]
fn blocks_fall_until_they_lie_on_something() {
    for (flags, low, high) in [("", 6, 7), (" stone", 6, 7), (" -m", 10, 11)] {
        let server = Server::new("fall");
        let mut world = empty();
        put(&mut world, [0, 5, 0], "sand");
        chest(&mut world, [0, 14, 0], 3);
        put(&mut world, [0, 18, 0], "red_wool");
        // Nothing carries this one but the ground of the world.
        put(&mut world, [1, 12, 0], "dirt");
        world::select(&server, [0, 10, 0], [1, 20, 0]);
        run(&server, &mut world, &format!("//fall{flags}"));
        assert_eq!(chests(&world, &[[0, low, 0], [0, 14, 0]]), [Some(3), None]);
        assert_eq!(at(&world, [0, high, 0]), "red_wool", "{flags}");
        let ground = if flags == " -m" { 10 } else { -64 };
        assert_eq!(at(&world, [1, ground, 0]), "dirt", "{flags}");
        let left = if flags == " stone" { "stone" } else { "air" };
        assert_eq!([18, 14].map(|y| at(&world, [0, y, 0])), [left; 2]);
        assert_eq!(
            places(&world, "stone", [0, -64, 0], [1, 30, 0]).len() % 3,
            0
        );
    }
}

#[test]
fn any_number_of_copies_goes_around() {
    let server = Server::new("revolve-any");
    // An arm of two times nine blocks to the east of the player.
    world::select(&server, [13, 64, -5], [21, 65, -5]);
    for line in ["//revolve 7", "//revolve 7 -r"] {
        let mut world = empty();
        for x in 13..22 {
            put(&mut world, [x, 64, -5], "stone");
            put(&mut world, [x, 65, -5], "oak_stairs[facing=east]");
        }
        run(&server, &mut world, line);
        let arms = |kind: &str| {
            let all = places(&world, kind, [-10, 64, -25], [30, 65, 15]);
            let all = all.into_iter().map(|[x, y, z]| [x - 10, y, z + 5]);
            all.collect::<std::collections::BTreeSet<_>>()
        };
        for kind in ["stone", "oak_stairs"] {
            let all = arms(kind);
            // A quarter turn changes nothing, so the four straight arms are the same and so are
            // the four between them.
            let turned = all.iter().map(|&[x, y, z]| [-z, y, x]);
            assert_eq!(turned.collect::<std::collections::BTreeSet<_>>(), all);
            let straight = all.iter().filter(|[x, _, z]| *x == 0 || *z == 0);
            assert_eq!(straight.count(), 4 * 9, "{line}");
            let slanted = all.iter().filter(|[x, _, z]| x * z != 0);
            let slanted: Vec<_> = slanted.collect();
            assert!(
                (4 * 6..=4 * 9).contains(&slanted.len()),
                "{line}: {slanted:?}"
            );
            assert!(
                slanted
                    .iter()
                    .all(|[x, _, z]| (x.abs() - z.abs()).abs() <= 1)
            );
        }
    }
}

#[test]
fn copies_turn_around_the_player() {
    let server = Server::new("revolve");
    let around = [[12, 64, -5], [10, 64, -3], [8, 64, -5], [10, 64, -7]];
    let facings = |world: &SimWorld| {
        around.map(|place| {
            let state = at(world, place);
            let facing = state.strip_prefix("chest[facing=");
            facing.map_or(state.clone(), |f| f.split(',').next().unwrap().to_owned())
        })
    };
    for (line, expected) in [
        ("//revolve 3", ["north", "east", "south", "west"]),
        ("//revolve 3 -r", ["north", "east", "south", "west"]),
        ("//revolve 1", ["north", "dirt", "south", "air"]),
        ("//revolve 3 -m stone", ["north", "dirt", "air", "air"]),
    ] {
        let mut world = empty();
        chest(&mut world, around[0], 4);
        put(&mut world, [12, 65, -5], "stone");
        put(&mut world, around[1], "dirt");
        // Air changes nothing where it is copied to.
        put(&mut world, [10, 66, -3], "sand");
        world::select(&server, [12, 64, -5], [12, 66, -5]);
        run(&server, &mut world, line);
        assert_eq!(facings(&world), expected, "{line}");
        let copies = expected
            .iter()
            .filter(|&&name| name != "dirt" && name != "air");
        let numbers = chests(&world, &around).into_iter().flatten();
        assert_eq!(
            numbers.filter(|&number| number == 4).count(),
            copies.count()
        );
        assert_eq!(at(&world, [10, 66, -3]), "sand");
        let stones = places(&world, "stone", [5, 65, -10], [15, 65, 0]).len();
        assert_eq!(stones, if line.contains('1') { 2 } else { 4 }, "{line}");
    }
    // The later copy wins, and `-r` turns the other way.
    for (line, state) in [("//revolve 3", "west"), ("//revolve 3 -r", "east")] {
        let mut world = empty();
        put(&mut world, [10, 64, -5], "chest[facing=north]");
        world::select(&server, [10, 64, -5], [10, 64, -5]);
        run(&server, &mut world, line);
        assert!(at(&world, [10, 64, -5]).contains(state), "{line}");
    }
    assert!(server.type_line("//revolve 361")[0].contains("360"));
    let mut world = empty();
    let pig = world::entity(1, "pig", [10.5, 64.0, -2.5]);
    world.all_entities().push(pig);
    world::select(&server, [10, 64, -3], [10, 64, -3]);
    let told = run(&server, &mut world, "//revolve 1 -eb");
    assert_eq!(told[1], "Entities copied: 1.");
    assert_eq!(world.all_entities()[1].pos, [10.5, 64.0, -6.5]);
    run(&server, &mut world, "//stack 2 up -e");
    assert_eq!(world.all_entities().len(), 4);
    let unique: std::collections::HashSet<_> = world::ids(&mut world).into_iter().collect();
    assert_eq!(unique.len(), 4);
}

#[test]
fn regen_makes_the_selection_anew() {
    let server = Server::new("regen");
    let mut world = empty();
    put(&mut world, [20, 70, 3], "chest[facing=north]");
    world::select(&server, [-3, 60, 0], [20, 70, 3]);
    let told = run(&server, &mut world, "//regen");
    assert!(told[0].starts_with("1,056 blocks changed"), "{told:?}");
    assert_eq!(
        [[-3, 60, 0], [20, 70, 3], [21, 70, 3], [20, 71, 3]].map(|place| at(&world, place)),
        ["red_wool", "red_wool", "air", "air"]
    );
    let biome = |world: &SimWorld| {
        world
            .section(SectionPos::new(0, 4, 0))
            .unwrap()
            .biomes
            .clone()
    };
    let before = biome(&world);
    run(&server, &mut world, "//regen -b");
    assert_ne!(biome(&world), before);
    // A text stands for the same number as in the game.
    run(&server, &mut world, "//regen -7");
    run(&server, &mut world, "//regen hello");
    let seeds = server.seeds.lock().unwrap();
    assert!(seeds.contains(&None) && seeds.contains(&Some(-7)));
    assert_eq!(seeds.last(), Some(&Some(99_162_322)));
}

#[test]
fn regen_can_go_into_the_clipboard() {
    let mut server = Server::new("regen-copy");
    let mut world = empty();
    world::select(&server, [0, 0, 0], [3, 3, 3]);
    let told = run(&server, &mut world, "//regen -c");
    assert!(told[0].contains("64") && told[0].contains('1'), "{told:?}");
    assert_eq!(at(&world, [1, 1, 1]), "air");
    let clipboard = |server: &Server| {
        let session = server.state.sessions.get(server.sender);
        session
            .with(|session| session.clipboard().cloned())
            .unwrap()
    };
    let content = clipboard(&server);
    assert_eq!(content.clipboard.content().unwrap().entity_count(), 1);

    // One that fails leaves the one before.
    server.trouble = Some(Trouble::Missing);
    let told = run(&server, &mut world, "//regen -c");
    assert!(told[0].contains("native build"), "{told:?}");
    assert_eq!(told.len(), 1);
    assert_eq!(
        clipboard(&server).clipboard.bounds(),
        content.clipboard.bounds()
    );
    assert!(clipboard(&server).clipboard.content().is_ok());
    let told = run(&server, &mut world, "//regen");
    assert!(told[0].ends_with("Nothing has changed."), "{told:?}");
}

#[test]
fn regen_has_a_limit_of_chunks() {
    let mut server = Server::new("regen-limit");
    server.denied.push(UNRESTRICTED);
    server.configure("limits.default.max-regen-chunks = 3");
    world::select(&server, [0, 0, 0], [31, 0, 31]);
    let told = server.type_line("//regen").join(" ");
    assert!(told.contains("4 chunks") && told.contains('3'), "{told}");
    assert!(server.edits.borrow().is_empty());
}
