//! `#fullcopy` in brushes, tools and commands.

use std::collections::BTreeSet;
use std::time::SystemTime;

use souledit_core::common::shared::Failure;
use souledit_core::op::{Operation, SearchStep};
use souledit_core::sim::SimWorld;
use souledit_core::trace::Sight;
use souledit_core::world::OldWorld as _;
use soulkit::command::run::suggest;

use crate::COMMANDS;
use crate::limits::UNRESTRICTED;
use crate::testing::world::{at, block, carry_out, empty, put, run, select};
use crate::testing::{Server, english};

const STICK: &str = "minecraft:stick";

/// Where the player stands.
const HERE: [i32; 3] = [10, 64, -5];

fn server(name: &str) -> Server {
    let mut server = Server::new(name);
    server.state.start(SystemTime::now()).unwrap();
    server.held = Some(STICK);
    server
}

/// Copies a post: this block where the player stands, air and white wool above it.
fn copy(server: Server, state: &str) -> Server {
    let mut world = empty();
    put(&mut world, HERE, state);
    put(&mut world, [HERE[0], HERE[1] + 2, HERE[2]], "white_wool");
    select(&server, HERE, [HERE[0], HERE[1] + 2, HERE[2]]);
    run(&server, &mut world, "//copy");
    server.again()
}

/// Dirt at y = 63 around 0, 0.
fn meadow() -> SimWorld {
    let mut world = empty();
    for x in -12..=12 {
        for z in -12..=12 {
            put(&mut world, [x, 63, z], "dirt");
        }
    }
    world
}

fn click(server: &mut Server, world: &mut SimWorld) -> Vec<String> {
    let target = block([0, 63, 0]);
    server.sight = Some(Sight {
        at: target,
        before: target.offset([0, 1, 0]),
        state: Some(world.state(target).unwrap()),
        is_hit: true,
    });
    let told = server.click(STICK);
    let edit = server.edits.borrow_mut().pop();
    edit.map_or(told, |edit| carry_out(edit, world))
}

/// Why an edit stops before it changes anything.
fn stopped(server: &Server, line: &str) -> String {
    assert_eq!(server.type_line(line), [""; 0], "{line}");
    let edit = server.edits.borrow_mut().pop().unwrap();
    let Operation::Search(mut search) = edit.operation else {
        panic!("{line} reads no files");
    };
    assert!(matches!(search.whole_step(&[], &empty()), SearchStep::Done));
    match search.failure() {
        Some(Failure::Builds(why)) => english(why),
        other => panic!("{line}: {other:?}"),
    }
}

/// The blocks at this height that are not the ones of the meadow.
fn posts(world: &SimWorld, y: i32) -> Vec<([i32; 2], String)> {
    let all = (-14..=14).flat_map(|x| (-14..=14).map(move |z| [x, z]));
    all.map(|[x, z]| ([x, z], at(world, [x, y, z])))
        .filter(|(_, state)| !["dirt", "air"].contains(&state.as_str()))
        .collect()
}

#[test]
fn a_brush_scatters_whole_builds() {
    let mut server = server("full-copy-scatter");
    assert!(server.type_line("/brush scatter #fullcopy")[0].contains("//copy"));
    server = copy(server, "stone");
    let bound = server.type_line("/brush scatter #fullcopy 6 7 2");
    assert!(bound[0].contains("is now the brush"), "{bound:?}");
    // The brush keeps the clipboard it was bound with.
    server = copy(server, "sand");
    let mut world = meadow();
    click(&mut server, &mut world);
    let (low, high) = (posts(&world, 63), posts(&world, 65));
    assert_eq!((low.len(), high.len()), (7, 7));
    for ((foot, state), (head, top)) in low.iter().zip(&high) {
        assert_eq!(
            (foot, state.as_str(), top.as_str()),
            (head, "stone", "white_wool")
        );
    }
    let again = server.type_line("/brush scatter #fullcopy 6 7 2");
    assert!(again[0].contains("is now the brush"), "{again:?}");
    let mut world = meadow();
    click(&mut server, &mut world);
    assert!(posts(&world, 63).iter().all(|(_, state)| state == "sand"));
}

#[test]
fn schematics_come_from_files_and_folders() {
    let mut server = server("full-copy-files");
    for state in ["stone", "sand", "red_wool"] {
        server = copy(server, state);
        server.type_line(&format!("/schem save posts/{state}"));
    }
    server.type_line("/clearclipboard");
    server = server.again();
    let feet = |server: &mut Server, line: &str| {
        let mut world = meadow();
        let bound = server.type_line(line);
        assert!(bound[0].contains("is now the brush"), "{line}: {bound:?}");
        click(server, &mut world);
        // The second time the files have been read.
        world = meadow();
        click(server, &mut world);
        assert_eq!(posts(&world, 63).len(), posts(&world, 65).len());
        let feet = posts(&world, 63).into_iter().map(|(_, state)| state);
        feet.collect::<BTreeSet<_>>()
    };
    let one = feet(&mut server, "/brush scatter #fullcopy[posts/sand] 9 9 1");
    assert_eq!(one, ["sand".to_owned()].into());
    let any = feet(
        &mut server,
        "/brush scatter #fullcopy[posts/][true][true] 9 20 1",
    );
    assert_eq!(any.len(), 3, "{any:?}");

    let mut world = meadow();
    select(&server, [-3, 63, -3], [3, 63, 3]);
    put(&mut world, [1, 64, 1], "glass");
    run(&server, &mut world, "//set #fullcopy[posts/stone]");
    assert_eq!(at(&world, [1, 64, 1]), "glass", "air changes nothing");
    assert_eq!((posts(&world, 63).len(), posts(&world, 65).len()), (49, 49));
    let gone = stopped(&server, "//set #fullcopy[towns/a]");
    assert!(gone.contains("towns/a"), "{gone}");
    server.configure("brush.max-schematics = 2");
    server = server.again();
    let many = stopped(&server, "//set #fullcopy[posts/]");
    assert!(many.contains("at most 2"), "{many}");

    let mut all = soulkit::command::spec::all(COMMANDS);
    let set = all.find(|command| command.names.contains(&"/set")).unwrap();
    let line = "50%#fullcopy[posts/s";
    let offered = suggest(set, line, &server).texts;
    assert_eq!(offered.len(), 2, "{offered:?}");
    server.denied = vec!["souledit.schematic.load"];
    server = server.again();
    assert_eq!(suggest(set, line, &server).texts, [""; 0]);
    let denied = server.type_line("//set #fullcopy[posts/stone]");
    assert!(denied[0].contains("may not load schematics"), "{denied:?}");
}

#[test]
fn each_edit_takes_one_of_several_clipboards() {
    let mut server = server("full-copy-several");
    for state in ["stone", "sand", "red_wool"] {
        server = copy(server, state);
        server.type_line(&format!("/schem save posts/{state}"));
    }
    server.type_line("/schem loadall posts");
    server = server.again();
    let mut seen = BTreeSet::new();
    select(&server, [-3, 63, -3], [3, 63, 3]);
    for seed in 0..20 {
        server.seed.set(seed);
        server = server.again();
        let mut world = meadow();
        run(&server, &mut world, "//replace dirt #fullcopy");
        let feet: BTreeSet<_> = posts(&world, 63).into_iter().map(|(_, s)| s).collect();
        assert_eq!(feet.len(), 1, "{feet:?}");
        seen.extend(feet);
    }
    assert_eq!(seen.len(), 3);
}

#[test]
fn sizes_are_limited() {
    let mut server = server("full-copy-limits");
    server.denied.push(UNRESTRICTED);
    let mut world = empty();
    put(&mut world, HERE, "stone");
    select(&server, HERE, [HERE[0] + 13, HERE[1], HERE[2]]);
    run(&server, &mut world, "//copy");
    server = server.again();
    let large = server.type_line("/brush sphere #fullcopy 1");
    assert!(large[0].contains("at most 13 blocks"), "{large:?}");
    select(&server, [0, 64, 0], [1, 64, 0]);
    run(&server, &mut world, "//set #fullcopy");
    assert_eq!(at(&world, [1, 64, 0]), "stone");
    select(&server, HERE, [HERE[0] + 128, HERE[1], HERE[2]]);
    run(&server, &mut world, "//copy");
    server = server.again();
    let large = server.type_line("//set #fullcopy");
    assert!(large[0].contains("at most 128 blocks"), "{large:?}");
    let inside = server.type_line("//set #offset[0][1][0][#fullcopy]");
    assert!(inside[0].contains("cannot stand inside"), "{inside:?}");
}
