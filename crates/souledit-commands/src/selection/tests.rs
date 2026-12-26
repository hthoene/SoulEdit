//! The selection commands as a player and the console see them.

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::state::Direction;
use souledit_core::engine::{End, Summary};
use souledit_core::op::{Operation, SearchStep};
use souledit_core::sim::{SimClock, SimWorld, states};

use crate::Click;
use crate::limits::UNRESTRICTED;
use crate::session::Sender;
use crate::testing::world::{carry_out, empty, put, run, select};
use crate::testing::{Server, english};

const WORLD: &str = "minecraft:overworld";

fn area(server: &Server) -> Option<BlockBox> {
    let session = server.state.sessions.get(server.sender);
    session.with(|s| s.selections.shape(WORLD).ok().map(|shape| shape.bounds()))
}

fn block(x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos::new(x, y, z)
}

fn boxed(a: [i32; 3], b: [i32; 3]) -> BlockBox {
    let [a, b] = [a, b].map(|[x, y, z]| block(x, y, z));
    BlockBox::new(a, b)
}

#[test]
fn points_belong_to_a_world_and_tell_the_volume() {
    let mut server = Server::new("pos");
    assert_eq!(server.type_line("//pos1"), ["First point: 10, 64, -5."]);
    assert_eq!(
        server.type_line("//pos2 ~1,~,~-1"),
        ["Second point: 11, 64, -6. Selected blocks: 4."]
    );
    assert_eq!(
        server.type_line("//pos2 11,64,-6"),
        ["The point is already at 11, 64, -6. Selected blocks: 4."]
    );
    assert_eq!(
        server.type_line("//hpos1"),
        ["First point: 20, 70, 5. Selected blocks: 840."]
    );
    server.type_line("//world world_nether");
    assert_eq!(server.type_line("//pos2"), ["Second point: 10, 64, -5."]);
    assert!(server.type_line("//size")[0].contains("//pos1"));
    assert_eq!(area(&server), Some(boxed([11, 64, -6], [20, 70, 5])));

    server.sender = Sender::Console;
    server.state.start(std::time::SystemTime::now()).unwrap();
    assert!(server.type_line("//pos1")[0].contains("coordinates"));
    assert!(server.type_line("//pos1 1,2,3")[0].contains("//world"));
    server.type_line("//world overworld");
    assert_eq!(server.type_line("//pos1 1,2,3"), ["First point: 1, 2, 3."]);
}

#[test]
fn sides_move_as_typed() {
    let mut server = Server::new("sides");
    let steps: &[(&str, [i32; 3], [i32; 3])] = &[
        // The player looks south.
        ("//expand 5", [0, 60, 0], [9, 69, 14]),
        ("//expand 5 2", [0, 60, -2], [9, 69, 14]),
        ("//expand 1 up,east", [0, 60, 0], [10, 70, 9]),
        ("//expand 1 2 ne", [-2, 60, -1], [10, 69, 11]),
        ("//expand vert", [0, -64, 0], [9, 319, 9]),
        ("//contract 3 down", [0, 60, 0], [9, 66, 9]),
        ("//contract 3 1 north", [0, 60, 1], [9, 69, 6]),
        ("//contract 10 up", [0, 60, 0], [9, 69, 9]),
        ("//shift 4 west", [-4, 60, 0], [5, 69, 9]),
        ("//outset 2", [-2, 58, -2], [11, 71, 11]),
        ("//outset 2 -h", [-2, 60, -2], [11, 69, 11]),
        ("//inset 2 -v", [0, 62, 0], [9, 67, 9]),
        ("//chunk -s", [0, 0, 0], [15, 255, 15]),
    ];
    let commands = |server: &Server| {
        for (line, low, high) in steps {
            server.type_line("//pos 0,60,0 9,69,9");
            let answer = server.type_line(line);
            assert_eq!(area(server), Some(boxed(*low, *high)), "{line}: {answer:?}");
        }
    };
    commands(&server);
    assert!(server.type_line("//expand -5")[0].contains("//contract"));
    assert!(server.type_line("//contract -5 up")[0].contains("//expand"));
    server.type_line("//sel extend");
    commands(&server);

    server.sender = Sender::Console;
    server.state.start(std::time::SystemTime::now()).unwrap();
    server.type_line("//world overworld");
    server.type_line("//pos 0,60,0 9,69,9");
    assert!(server.type_line("//expand 5")[0].contains("fixed direction"));
    server.type_line("//expand vert");
    assert_eq!(area(&server), Some(boxed([0, -64, 0], [9, 319, 9])));
}

#[test]
fn chunks_are_chosen_by_blocks_or_by_number() {
    let server = Server::new("chunk");
    for (line, low) in [
        ("//chunk", [0, 0, -16]),
        ("//chunk 100,-20", [96, 0, -32]),
        ("//chunk 100,-1,-20", [96, -256, -32]),
        ("//chunk -c 3,1,-2", [48, 256, -32]),
        ("//chunk -c ~1,~", [16, 0, -16]),
    ] {
        server.type_line(line);
        let high = [low[0] + 15, low[1] + 255, low[2] + 15];
        assert_eq!(area(&server), Some(boxed(low, high)), "{line}");
    }
    assert!(server.type_line("//chunk -c 999999999,0")[0].contains("outside"));
    server.configure("selection.chunk-full-height = true");
    server.type_line("//chunk");
    assert_eq!(area(&server), Some(boxed([0, -64, -16], [15, 319, -1])));
}

#[test]
fn shapes_are_converted_and_keep_their_rules() {
    let server = Server::new("sel");
    server.type_line("//pos 0,60,0 9,69,9");
    assert!(server.type_line("//sel sphere")[0].contains("sphere"));
    assert_eq!(area(&server), None);
    let line = server.type_line("//pos 0,60,0 3,60,0");
    assert_eq!(line[0], "Centre: 0, 60, 0.");
    assert!(line[1].starts_with("The shape now reaches to 3, 60, 0. Selected blocks: "));
    assert!(server.type_line("//expand 2 up")[0].contains("opposite sides"));
    assert_eq!(server.type_line("//size")[0], "Shape: sphere");
    server.type_line("//sel");
    assert_eq!(area(&server), None);
    assert_eq!(
        server.type_line("//pos1"),
        ["Centre: 10, 64, -5. Selected blocks: 1."]
    );

    let unknown = server.type_line("//sel ball").remove(0);
    assert_eq!(unknown.lines().count(), 9);
    assert!(server.type_line("//sel cuboid=stone")[0].contains("no such shape"));
    server.type_line("/; hull -d");
    server.type_line("//world the_nether");
    assert_eq!(
        server.type_line("//pos2")[0],
        "Point 1: 10, 64, -5. Selected blocks: 1."
    );
}

#[test]
fn points_are_limited() {
    let mut server = Server::new("points");
    server.denied.push(UNRESTRICTED);
    server.type_line("//sel poly");
    server.type_line("//pos1 0,0,0");
    for n in 1..20 {
        assert!(server.type_line(&format!("//pos2 {n},0,{}", n * n))[0].starts_with("Point"));
    }
    assert!(server.type_line("//pos2 0,0,99")[0].contains("20 points"));
}

/// Runs the search a command has ordered and answers what is told then.
fn search(server: &Server, world: &SimWorld) -> Vec<String> {
    let edit = server.edits.borrow_mut().pop().unwrap();
    let Operation::Search(mut search) = edit.operation else {
        panic!("no search");
    };
    let mut chunks = Vec::new();
    while let SearchStep::Read(next) = search.whole_step(&chunks, world) {
        chunks = next;
    }
    let summary = Summary {
        end: End::Done,
        changed: 0,
        entities: 0,
        left_out: 0,
        not_loaded: 0,
        updated: 0,
        unpaid: Vec::new(),
        took_ns: 1,
    };
    let lines = edit.tell.unwrap().about(&summary);
    lines.iter().map(english).collect()
}

#[test]
fn fuzzy_selections_find_connected_blocks() {
    let mut server = Server::new("fuzzy");
    let table = states();
    let state = |text| table.parse(text).unwrap();
    let mut world = SimWorld::new(-4..=19, state("air"), SimClock::default());
    for x in 0..40 {
        world.set_state(block(x, 5, 0), state("dirt"));
        world.set_state(block(x, 6, 0), state("stone"));
    }
    let first = |line: &str| server.type_line(line).remove(0);
    assert!(first("//sel fuzzy").contains("fuzzy"));
    assert_eq!(server.type_line("//pos1 3,5,0"), [""; 0]);
    let told = search(&server, &world);
    assert_eq!(told, ["Selected 40 connected blocks at 3, 5, 0."]);
    assert_eq!(area(&server), Some(boxed([0, 5, 0], [39, 5, 0])));
    server.type_line("//pos2 3,6,0");
    search(&server, &world);
    assert_eq!(area(&server), Some(boxed([0, 5, 0], [39, 6, 0])));
    assert!(first("//pos 1,5,0 2,5,0").contains("one point"));

    assert!(server.type_line("//sel fuzzy=nothing")[0].contains("nothing"));
    server.type_line("//sel fuzzy=dirt,stone");
    server.type_line("//pos1 9,5,0");
    let told = search(&server, &world);
    assert_eq!(told, ["Selected 80 connected blocks at 9, 5, 0."]);
    server.type_line("//pos1 9,9,0");
    let told = search(&server, &world);
    assert_eq!(told, ["The block at 9, 9, 0 does not match dirt,stone."]);

    server.configure("limits.default.max-volume = 25");
    server.denied.push(UNRESTRICTED);
    server.type_line("//pos1 9,5,0");
    let told = search(&server, &world);
    assert_eq!(told.len(), 2, "{told:?}");
}

#[test]
fn the_wand_sets_points_until_it_is_switched_off() {
    let mut server = Server::new("wand");
    assert_eq!(server.type_line("//wand")[0], "minecraft:wooden_axe");
    assert_eq!(server.type_line("//wand -n")[0], "minecraft:compass");
    let press = |server: &Server, is_left, at| {
        let on = Some((at, Direction::Up));
        let click = Click { is_left, on };
        server.click_as("minecraft:wooden_axe", click)
    };
    press(&server, true, block(1, 2, 3)).unwrap();
    press(&server, false, block(3, 2, 1)).unwrap();
    assert_eq!(area(&server), Some(boxed([1, 2, 1], [3, 2, 3])));

    let is_on = |server: &Server| press(server, true, block(0, 0, 0)).is_some();
    assert!(is_on(&server));
    assert!(server.type_line("/toggleeditwand")[0].contains("/tool none"));
    assert!(!is_on(&server));
    server.type_line("/toggleeditwand");
    server.denied.push("souledit.selection.wand");
    assert!(!is_on(&server));
}

#[test]
fn the_outline_is_off_until_it_is_switched_on() {
    let server = Server::new("drawsel");
    assert!(server.type_line("//drawsel")[0].contains("shown"));
    assert!(server.type_line("//drawsel")[0].contains("hidden"));
    assert!(server.type_line("//drawsel off")[0].contains("hidden"));
}

#[test]
fn blocks_are_counted_and_listed_by_kind_or_state() {
    let server = Server::new("count");
    let mut world = empty();
    select(&server, [0, 0, 0], [9, 9, 9]);
    for x in 0..5 {
        put(&mut world, [x, 1, 1], "stone");
        put(
            &mut world,
            [x, 2, 1],
            if x < 2 { "oak_log[axis=x]" } else { "oak_log" },
        );
    }
    let mut run = |line: &str| run(&server, &mut world, line);
    assert_eq!(
        run("//count stone"),
        ["Matching blocks: 5 of 1,000, 0.500 %."]
    );
    assert!(run("//distr -p 1")[0].contains("//distr without -p"));
    let kinds = [
        "Blocks: 1,000",
        "99.000 % · minecraft:air · 990",
        "0.500 % · minecraft:oak_log · 5",
        "0.500 % · minecraft:stone · 5",
    ];
    assert_eq!(run("//distr"), kinds);
    assert_eq!(run("//distr -p 1"), kinds);
    assert_eq!(run("//distr -p 2")[0], "The last page is 1.");
    let states = [
        "Blocks: 5",
        "60.000 % · minecraft:oak_log[axis=y] · 3",
        "40.000 % · minecraft:oak_log[axis=x] · 2",
    ];
    assert_eq!(run("//distr -d -m oak_log"), states);

    assert!(run("//distr -c")[0].contains("clipboard is empty"));
    run("//copy");
    run("//rotate 90");
    select(&server, [0, 0, 0], [0, 0, 0]);
    assert_eq!(run("//distr -c"), kinds);
    assert_eq!(run("//distr -cd -m oak_log"), states);
}

#[test]
fn a_box_is_trimmed_to_what_is_built_in_it() {
    let server = Server::new("trim");
    let mut world = empty();
    put(&mut world, [3, 20, -40], "stone");
    put(&mut world, [70, 5, 9], "dirt");
    let whole = boxed([-90, -64, -90], [90, 319, 90]);
    let again = |server: &Server| select(server, [-90, -64, -90], [90, 319, 90]);
    again(&server);
    assert_eq!(
        run(&server, &mut world, "//trim"),
        ["The selection fits its blocks now. Selected blocks: 54,400."]
    );
    assert_eq!(area(&server), Some(boxed([3, 5, -40], [70, 20, 9])));
    run(&server, &mut world, "//trim stone");
    assert_eq!(area(&server), Some(boxed([3, 20, -40], [3, 20, -40])));

    again(&server);
    assert!(run(&server, &mut world, "//trim oak_log")[0].contains("No block"));
    assert_eq!(area(&server), Some(whole));
    server.type_line("//trim");
    let edit = server.edits.borrow_mut().pop().unwrap();
    server.type_line("//pos1 1,1,1");
    let now = area(&server);
    assert!(carry_out(edit, &mut world)[0].contains("in the meantime"));
    assert_eq!(area(&server), now);
    server.type_line("//sel sphere");
    assert!(server.type_line("//trim")[0].contains("Only boxes"));
}
