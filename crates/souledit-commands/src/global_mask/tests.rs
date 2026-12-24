//! What the global masks do to edits of all kinds.

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::state::Direction;
use souledit_core::sim::SimWorld;
use souledit_core::trace::Sight;

use crate::Click;
use crate::testing::Server;
use crate::testing::world::{at, block, carry_out, empty, put, run, select};

const STICK: &str = "minecraft:stick";
const PICKAXE: &str = "minecraft:iron_pickaxe";
/// Where the player stands and looks at.
const GROUND: [i32; 3] = [10, 63, -5];

/// Every place an edit of these tests can reach.
fn places() -> impl Iterator<Item = [i32; 3]> {
    let around = BlockBox::new(block([0, 56, -15]), block([20, 74, 5]));
    let (min, max) = (around.min(), around.max());
    (min.x..=max.x).flat_map(move |x| {
        (min.y..=max.y).flat_map(move |y| (min.z..=max.z).map(move |z| [x, y, z]))
    })
}

/// A player with a stick on ground of dirt and sand by turns over stone, with a step in it.
fn server(name: &str) -> Server {
    let mut server = Server::new(name);
    server.held = Some(STICK);
    let mut world = empty();
    for [x, y, z] in places() {
        let state = match y {
            60..63 => "stone",
            63 if (x + z) % 2 == 0 => "sand",
            63 => "dirt",
            64 if x == 13 => "dirt",
            _ => continue,
        };
        put(&mut world, [x, y, z], state);
    }
    server.sight = Some(Sight {
        at: block(GROUND),
        before: BlockPos::new(10, 64, -5),
        state: None,
        is_hit: true,
    });
    server.world = world;
    select(&server, [6, 61, -9], [14, 65, -1]);
    server
}

/// Clicks with an item on the ground.
fn click(server: &Server, item: &str, is_left: bool) {
    let on = Some((block(GROUND), Direction::Up));
    assert_eq!(
        server.click_as(item, Click { is_left, on }).unwrap(),
        [""; 0]
    );
}

/// Has the edit with and without a global mask for dirt, and compares.
fn compare(server: &Server, what: &str, order: impl Fn()) {
    let old = &server.world;
    let edited = |mask: &str| -> SimWorld {
        server.type_line(mask);
        order();
        let edit = server.edits.borrow_mut().pop();
        let edit = edit.unwrap_or_else(|| panic!("{what} makes no edit"));
        let mut world = old.clone();
        carry_out(edit, &mut world);
        world
    };
    let (free, limited) = (edited("//gmask"), edited("/gmask dirt"));
    let mut others = 0;
    for place in places() {
        let (was, would_be, is) = (at(old, place), at(&free, place), at(&limited, place));
        if was == "dirt" {
            assert_eq!(is, would_be, "{what} at {place:?}");
        } else {
            assert_eq!(is, was, "{what} at {place:?}");
            others += u32::from(would_be != was);
        }
    }
    assert!(others > 0, "{what} would only change dirt anyway");
}

#[test]
fn commands_of_all_kinds_change_only_what_matches() {
    let server = server("gmask-commands");
    run(&server, &mut server.world.clone(), "//copy");
    // Pasted as it was it would change nothing.
    server.type_line("//rotate 180");
    for line in [
        "//set glass",
        "//replace sand,dirt glass",
        "//walls glass",
        "//overlay glass",
        "//smooth 2",
        "//naturalize",
        "//hollow",
        "//deform y-=1",
        "//move 2 up",
        "//stack 1 down",
        "//paste",
        // Has a new clipboard, so it comes after the paste.
        "//cut",
        "//sphere glass 3",
        "//hcyl glass 3 2",
        "//generate glass x^2+y^2+z^2<1",
        "//fill glass 4 3",
        "/removenear sand,dirt 3",
        "/replacenear 3 sand,dirt glass",
        "/removebelow 1 3",
        "/snow 4",
    ] {
        compare(&server, line, || {
            assert_eq!(server.type_line(line), [""; 0], "{line}");
        });
    }
}

#[test]
fn clicks_change_only_what_matches() {
    let server = server("gmask-clicks");
    for bound in [
        "/brush sphere glass 3",
        "/brush smooth 4 3",
        "/tool repl glass",
    ] {
        server.type_line(bound);
        // The replacer changes the block it hits, which is dirt.
        if bound.contains("repl") {
            server.type_line("//gmask sand");
            click(&server, STICK, false);
            let edit = server.edits.borrow_mut().pop().unwrap();
            let told = carry_out(edit, &mut server.world.clone());
            assert!(told.last().unwrap().contains("//gmask"), "{told:?}");
        } else {
            compare(&server, bound, || click(&server, STICK, false));
        }
    }
    server.type_line("/superpickaxe area 2");
    // It breaks one kind of block: the mask is of the other or of the same.
    server.type_line("//gmask sand");
    click(&server, PICKAXE, true);
    let mut world = server.world.clone();
    let edit = server.edits.borrow_mut().pop().unwrap();
    carry_out(edit, &mut world);
    assert!(places().all(|place| at(&world, place) == at(&server.world, place)));
}

#[test]
fn both_masks_have_to_match_and_the_result_names_the_global_one() {
    let server = server("gmask-both");
    let mut world = server.world.clone();
    assert_eq!(
        server.type_line("//gmask sand"),
        ["Your edits now only change sand."]
    );
    let kept_out = "The global mask sand kept all blocks out. //gmask removes it.";
    let told = run(&server, &mut world, "//replace dirt glass");
    assert_eq!(told, ["0 blocks changed in 0.1 s.", kept_out]);
    // It is not to blame here.
    assert_eq!(run(&server, &mut world, "//replace glass dirt").len(), 1);
    assert_eq!(run(&server, &mut world, "//replace sand glass").len(), 1);
    assert_eq!(at(&world, [10, 63, -4]), "glass");

    server.type_line("/brush sphere stone 2");
    server.type_line("/mask dirt");
    click(&server, STICK, false);
    let edit = server.edits.borrow_mut().pop().unwrap();
    assert_eq!(carry_out(edit, &mut world).last().unwrap(), kept_out);

    assert_eq!(
        server.type_line("/gmask"),
        ["Your edits change all blocks again."]
    );
    assert_eq!(run(&server, &mut world, "//set stone").len(), 1);
}

#[test]
fn the_source_mask_looks_at_what_is_placed() {
    let server = server("gsmask");
    let mut world = server.world.clone();
    assert_eq!(
        server.type_line("/gsmask glass"),
        ["Your edits now only place glass."]
    );
    run(&server, &mut world, "//set 50%glass,50%ice");
    let count = |name: &str| places().filter(|&place| at(&world, place) == name).count();
    assert!(count("glass") > 0 && count("dirt") > 0);
    assert_eq!(count("ice"), 0);
    let told = run(&server, &mut world, "//replace dirt sand");
    assert!(
        told[1].contains("glass") && told[1].contains("//gsmask"),
        "{told:?}"
    );
    server.type_line("//gsmask");
    assert_eq!(run(&server, &mut world, "//replace dirt sand").len(), 1);
}

#[test]
fn random_choices_of_mask_and_pattern_are_independent() {
    let server = server("gmask-random");
    let mut world = server.world.clone();
    server.type_line("//gmask %50");
    run(&server, &mut world, "//set 50%glass,50%ice");
    let count = |name: &str| places().filter(|&place| at(&world, place) == name).count();
    // 405 blocks: a quarter each.
    assert!((60..140).contains(&count("glass")) && (60..140).contains(&count("ice")));
}

#[test]
fn reading_and_the_glass_below_a_player_are_not_limited() {
    let mut server = server("gmask-free");
    let mut world = server.world.clone();
    server.type_line("//gmask sand");
    assert!(run(&server, &mut world, "//count dirt")[0].contains("45"));
    let told = run(&server, &mut world, "//copy");
    assert_eq!(told.len(), 1, "{told:?}");
    server.type_line("//gmask");
    run(&server, &mut world, "//paste");
    server.type_line("//gmask sand");
    server.type_line("/up 5 -g");
    let edit = server.edits.borrow_mut().pop().unwrap();
    assert!(edit.then.is_some());
    carry_out(edit, &mut server.world);
    assert_eq!(at(&server.world, [10, 68, -5]), "glass");
}

#[test]
fn the_masks_outlast_a_restart_and_are_shown() {
    let mut server = server("gmask-restart");
    server.type_line("//gmask #region");
    server.type_line("//gsmask !stone");
    let shown = |server: &Server| {
        let lines = server.type_line("//limits");
        lines[lines.len() - 2..].join(" ")
    };
    let both = "Only changed, set with //gmask: #region Only placed, set with //gsmask: !stone";
    assert_eq!(shown(&server), both);
    // The selection of the moment it was set counts.
    select(&server, [0, 61, -9], [8, 65, -1]);
    server = server.again();
    let mut world = server.world.clone();
    run(&server, &mut world, "//set glass");
    assert_eq!(at(&world, [5, 63, -5]), "sand");
    assert_eq!(at(&world, [6, 63, -5]), "glass");

    let slot = server.state.sessions.get(server.sender);
    let stored = slot.with(|session| serde_json::to_string(session).unwrap());
    let read = serde_json::from_str(&stored).unwrap();
    slot.change(|session| *session = read);
    server = server.again();
    assert_eq!(shown(&server), both);
    let mut world = server.world.clone();
    run(&server, &mut world, "//set glass");
    assert_eq!(
        at(&world, [5, 63, -5]),
        "glass",
        "the present selection counts now"
    );
}

#[test]
fn a_mask_that_cannot_be_used_stops_the_edit() {
    let server = server("gmask-unusable");
    let clicked = server.type_line("//gmask #id");
    assert!(clicked[0].contains("tools and brushes"), "{clicked:?}");
    assert_eq!(
        server.type_line("//gmask stoone")[1],
        "/gmask stoone ← here"
    );
    assert_eq!(server.type_line("//set glass"), [""; 0]);
    assert_eq!(server.edits.take().len(), 1);
    server.type_line("//gmask {[0][3]");
    server.type_line("/placement pos1");
    server.type_line("//desel");
    let server = server.again();
    let told = server.type_line("//sphere glass 2");
    assert!(server.edits.borrow().is_empty(), "{told:?}");
}
