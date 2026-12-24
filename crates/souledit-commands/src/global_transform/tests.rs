//! What the transforms of a session and of a brush do to edits of all kinds.

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::state::Direction;
use souledit_core::sim::SimWorld;
use souledit_core::trace::Sight;
use souledit_core::world::OldWorld;

use crate::Click;
use crate::testing::Server;
use crate::testing::world::{at, block, carry_out, empty, put, run, select};

const STICK: &str = "minecraft:stick";
const PICKAXE: &str = "minecraft:iron_pickaxe";
/// What the player looks at.
const GROUND: [i32; 3] = [10, 63, -5];
/// The transform of most tests, and how far it goes.
const FAR: &str = "#offset[20][3][0]";
const BY: [i32; 3] = [20, 3, 0];

/// Every place an edit of these tests can reach.
fn places() -> impl Iterator<Item = BlockPos> {
    let around = BlockBox::new(block([-10, 40, -25]), block([50, 90, 15]));
    let (min, max) = (around.min(), around.max());
    (min.x..=max.x).flat_map(move |x| {
        (min.y..=max.y).flat_map(move |y| (min.z..=max.z).map(move |z| BlockPos::new(x, y, z)))
    })
}

/// A player with a stick on a floor of dirt with some sand, and stone below.
fn server(name: &str) -> Server {
    let mut server = Server::new(name);
    server.held = Some(STICK);
    let mut world = empty();
    for x in 0..=20 {
        for z in -15..=5 {
            put(&mut world, [x, 62, z], "stone");
            let top = if (x + z) % 3 == 0 { "sand" } else { "dirt" };
            put(&mut world, [x, 63, z], top);
        }
    }
    server.sight = Some(Sight {
        at: block(GROUND),
        before: block([10, 64, -5]),
        state: None,
        is_hit: true,
    });
    server.world = world;
    select(&server, [6, 61, -9], [14, 65, -1]);
    server
}

fn click(server: &Server, item: &str, is_left: bool) {
    let on = Some((block(GROUND), Direction::Up));
    assert_eq!(
        server.click_as(item, Click { is_left, on }).unwrap(),
        [""; 0]
    );
}

/// What an order leaves in the world of the server.
fn after(server: &Server, order: impl Fn()) -> SimWorld {
    order();
    let mut world = server.world.clone();
    carry_out(server.edits.borrow_mut().pop().unwrap(), &mut world);
    world
}

/// The blocks that two worlds do not share.
fn changed(old: &SimWorld, new: &SimWorld) -> Vec<(BlockPos, String)> {
    let state = |world: &SimWorld, at| world.state(at).unwrap();
    places()
        .filter(|&at| state(old, at) != state(new, at))
        .map(|place| (place, at(new, [place.x, place.y, place.z])))
        .collect()
}

/// Has the order with and without a transform and compares where the blocks land.
fn is_moved(server: &Server, set: &str, remove: &str, order: impl Fn()) {
    let plain = after(server, &order);
    server.type_line(set);
    let moved = after(server, &order);
    server.type_line(remove);
    let mut expected = server.world.clone();
    let blocks = changed(&server.world, &plain);
    assert_ne!(blocks, []);
    for (place, state) in blocks {
        let place = place.offset(BY);
        put(&mut expected, [place.x, place.y, place.z], &state);
    }
    assert_eq!(changed(&expected, &moved), []);
}

#[test]
fn edits_of_all_kinds_are_moved() {
    let server = server("gtransform-commands");
    run(&server, &mut server.world.clone(), "//copy");
    let set = format!("//gtransform {FAR}");
    for line in [
        "//set glass",
        "//replace sand glass",
        "//walls glass",
        "//sphere glass 3",
        "//generate glass x^2+y^2+z^2<1",
        "//fill glass 4 3",
        "/replacenear 3 sand glass",
    ] {
        is_moved(&server, &set, "//gtransform", || {
            assert_eq!(server.type_line(line), [""; 0], "{line}");
        });
    }
    // Pasted where it was, it is there a second time.
    server.type_line(&set);
    let pasted = after(&server, || {
        server.type_line("//paste -o");
    });
    for x in 6..=14 {
        for z in -9..=-1 {
            let (from, to) = ([x, 63, z], [x + 20, 66, z]);
            assert_eq!(at(&pasted, to), at(&server.world, from));
        }
    }
}

#[test]
fn clicks_are_moved_by_the_session_and_brushes_by_their_own_too() {
    let server = server("gtransform-clicks");
    let global = format!("//gtransform {FAR}");
    server.type_line("/tool repl glass");
    is_moved(&server, &global, "//gtransform", || {
        click(&server, STICK, false);
    });
    server.type_line("/superpickaxe area 2");
    is_moved(&server, &global, "//gtransform", || {
        click(&server, PICKAXE, true);
    });
    server.type_line("//none");
    assert!(server.type_line("/transform #offset[1][0][0]")[0].contains("no brush"));
    server.type_line("/brush sphere glass 2");
    is_moved(&server, &global, "//gtransform", || {
        click(&server, STICK, false);
    });
    assert_eq!(
        server.type_line("/transform #offset[20][0][0]"),
        ["The brush now places its blocks with #offset[20][0][0]."]
    );
    let world = after(&server, || click(&server, STICK, false));
    assert_eq!(at(&world, [30, 63, -5]), "glass");
    assert_eq!(at(&world, GROUND), at(&server.world, GROUND));
    // That of the brush first: the other way round it would land at x = 30.
    server.type_line("/transform #scale[2][1][1]");
    server.type_line("//gtransform #offset[10][0][0]");
    let world = after(&server, || click(&server, STICK, false));
    let row = (0..40).filter(|&x| at(&world, [x, 63, -5]) == "glass");
    assert_eq!(row.collect::<Vec<_>>(), (15..=24).collect::<Vec<_>>());
    server.type_line("//gtransform");
    assert_eq!(
        server.type_line("/transform"),
        ["The brush places its blocks as they are again."]
    );
    let world = after(&server, || click(&server, STICK, false));
    assert_eq!(at(&world, GROUND), "glass");
}

#[test]
fn a_click_is_what_everything_turns_around() {
    let server = server("gtransform-center");
    // The player stands elsewhere, so that only the click can be meant.
    server.type_line("/brush sphere glass 1");
    let plain = after(&server, || click(&server, STICK, false));
    server.type_line("//gtransform #rotate[0][90][0]");
    let turned = after(&server, || click(&server, STICK, false));
    assert_eq!(changed(&plain, &turned), []);
}

#[test]
fn masks_of_the_command_look_at_the_source_and_global_ones_at_the_target() {
    let mut server = server("gtransform-masks");
    // Where the sand would land there is ice at some places.
    for x in 26..=30 {
        for z in -9..=-1 {
            put(&mut server.world, [x, 66, z], "ice");
        }
    }
    server.type_line(&format!("//gtransform {FAR}"));
    let all = after(&server, || {
        server.type_line("//replace sand glass");
    });
    let all = changed(&server.world, &all);
    assert!(all.iter().all(|(place, state)| {
        let from = place.offset(BY.map(|by| -by));
        state == "glass" && at(&server.world, [from.x, from.y, from.z]) == "sand"
    }));
    for mask in ["//gmask ice", "/mask ice"] {
        let limited = if mask.starts_with("//gmask") {
            server.type_line(mask);
            let limited = after(&server, || {
                server.type_line("//replace sand glass");
            });
            server.type_line("//gmask");
            limited
        } else {
            server.type_line("/brush set cube 4 glass");
            server.type_line(mask);
            after(&server, || click(&server, STICK, false))
        };
        let limited = changed(&server.world, &limited);
        assert!(!limited.is_empty() && limited.len() < all.len().max(46));
        for (place, _) in limited {
            assert_eq!(at(&server.world, [place.x, place.y, place.z]), "ice");
        }
    }
}

#[test]
fn undo_copies_and_the_block_to_stand_on_stay() {
    let mut server = server("gtransform-free");
    let mut world = server.world.clone();
    server.type_line(&format!("//gtransform {FAR}"));
    let told = run(&server, &mut world, "//count sand");
    assert!(told[0].contains("27"), "{told:?}");
    run(&server, &mut world, "//copy");
    server.type_line("//gtransform");
    let pasted = after(&server, || {
        server.type_line("//paste -o");
    });
    assert_eq!(changed(&server.world, &pasted), []);
    server.type_line(&format!("//gtransform {FAR}"));
    server.type_line("/up 5 -g");
    let edit = server.edits.borrow_mut().pop().unwrap();
    carry_out(edit, &mut server.world);
    assert_eq!(at(&server.world, [10, 68, -5]), "glass");
}

#[test]
fn what_becomes_too_much_is_refused() {
    let mut server = server("gtransform-limits");
    server.denied.push("souledit.limit.unrestricted");
    server.configure("limits.default.max-volume = 5000\nlimits.default.max-brush-radius = 6");
    server.type_line("//gtransform #scale[3][3][3]");
    let told = server.type_line("//set glass");
    assert!(
        told[0].contains("10,935") && told[0].contains("5,000"),
        "{told:?}"
    );
    server.type_line("//gtransform #scale[2][2][2]");
    assert_eq!(server.type_line("//set glass"), [""; 0]);
    server.edits.take();
    // Three times two is as large as a brush may be, four times two is not.
    server.type_line("//gtransform");
    server.type_line("/brush set cube 2 glass");
    assert!(server.type_line("/transform #scale[3][1][1]")[0].contains("now places"));
    let told = server.type_line("/transform #scale[4][1][1]");
    assert!(told[0].contains("at most 6"), "{told:?}");
    server.type_line("/transform");
    server.type_line("//gtransform #scale[4][1][1]");
    let on = Some((block(GROUND), Direction::Up));
    let made = Click { is_left: false, on };
    let told = server.click_as(STICK, made).unwrap();
    assert!(told[0].contains("at most 6"), "{told:?}");
    server.type_line("//gtransform #offset[0][1][0]");
    let told = server.type_line("//deform gmegabuf(0,1);y-=1");
    assert!(told[0].contains("no transform"), "{told:?}");
    assert!(server.edits.borrow().is_empty());
}

#[test]
fn it_outlasts_a_restart_and_is_shown() {
    let mut server = server("gtransform-restart");
    assert_eq!(
        server.type_line(&format!("//gtransform {FAR}")),
        [format!("Your edits now place their blocks with {FAR}.")]
    );
    server.type_line("/brush set cube 1 glass");
    server.type_line("/transform #offset[0][2][0]");
    let slot = server.state.sessions.get(server.sender);
    let stored = slot.with(|session| serde_json::to_string(session).unwrap());
    let read = serde_json::from_str(&stored).unwrap();
    slot.change(|session| *session = read);
    server = server.again();
    let shown = server.type_line("//limits");
    assert_eq!(
        *shown.last().unwrap(),
        format!("Placed, set with //gtransform: {FAR}")
    );
    let world = after(&server, || click(&server, STICK, false));
    assert_eq!(at(&world, [30, 68, -5]), "glass");
    assert_eq!(
        server.type_line("//gtransform"),
        ["Your edits place their blocks as they are again."]
    );
}

#[test]
fn mistakes_are_marked() {
    let server = server("gtransform-mistakes");
    let told = server.type_line("//gtransform #ofset[1][2][3]");
    assert!(told[0].contains("no transform #ofset"), "{told:?}");
    assert!(told[1].contains("← here"), "{told:?}");
    let lines = server.type_line("/transforms rot");
    assert_eq!(lines[0], "#rotate[x][y][z][transform]");
}
