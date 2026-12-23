//! Binding tools and what their clicks do to a world.

use souledit_core::common::state::Direction;
use souledit_core::common::state::Direction::{East, Up};
use souledit_core::trace::Sight;
use souledit_core::world::OldWorld as _;

use crate::testing::Server;
use crate::testing::world::{at, block, carry_out, put};
use crate::{Click, Taker, taker};

const STICK: &str = "minecraft:stick";
const AXE: &str = "minecraft:wooden_axe";
const COMPASS: &str = "minecraft:compass";
const RIGHT: bool = false;
const LEFT: bool = true;

/// A player with a stick.
fn server(name: &str) -> Server {
    let mut server = Server::new(name);
    server.held = Some(STICK);
    server
}

/// Clicks a side of a block with the stick and carries out what comes of it.
fn hit(server: &mut Server, is_left: bool, at: [i32; 3], side: Direction) -> Vec<String> {
    let on = Some((block(at), side));
    let told = server.click_as(STICK, Click { is_left, on }).unwrap();
    let edit = server.edits.borrow_mut().pop();
    edit.map_or(told, |edit| {
        assert!(edit.is_quiet && edit.recording.is_some());
        carry_out(edit, &mut server.world)
    })
}

fn looks_at(server: &mut Server, at: [i32; 3], side: Direction) {
    server.sight = Some(Sight {
        at: block(at),
        before: block(at).offset(side.offset()),
        state: server.world.state(block(at)),
        is_hit: true,
    });
}

#[test]
fn the_replacer_places_its_pattern_and_takes_blocks() {
    let mut server = server("tool-repl");
    put(&mut server.world, [0, 0, 0], "stone");
    put(&mut server.world, [1, 0, 0], "oak_log[axis=x]");
    assert_eq!(
        server.type_line("/tool repl dirrt")[1],
        "/tool repl dirrt ← here"
    );
    assert!(server.type_line("/tool repl dirt")[0].contains(STICK));
    hit(&mut server, RIGHT, [0, 0, 0], Up);
    assert_eq!(at(&server.world, [0, 0, 0]), "dirt");
    let told = hit(&mut server, LEFT, [1, 0, 0], Up);
    assert_eq!(told, ["The tool now places minecraft:oak_log[axis=x]."]);
    hit(&mut server, RIGHT, [0, 0, 0], Up);
    assert_eq!(at(&server.world, [0, 0, 0]), "oak_log[axis=x]");
    // Into the air: nothing is hit.
    assert_eq!(server.click(STICK), [""; 0]);

    server.denied.push("souledit.tool.repl");
    assert!(hit(&mut server, RIGHT, [1, 0, 0], Up)[0].contains("no longer"));
    // It still can be let go.
    assert!(server.type_line("/tool none")[0].contains("as usual"));
    assert!(server.type_line("/none")[0].contains("Bind one"));
}

#[test]
fn a_tool_has_no_settings_of_a_brush() {
    let server = server("tool-settings");
    server.type_line("/tool info");
    assert!(server.type_line("/size 3")[0].contains("no brush"));
    assert!(server.type_line("/brush none")[0].contains("no brush any more"));
}

#[test]
fn the_cycler_goes_through_states() {
    let mut server = server("tool-cycler");
    put(
        &mut server.world,
        [0, 0, 0],
        "oak_stairs[facing=north,half=bottom]",
    );
    put(&mut server.world, [1, 0, 0], "stone");
    server.type_line("/cycler");
    assert_eq!(hit(&mut server, RIGHT, [0, 0, 0], Up), ["facing: south"]);
    assert_eq!(hit(&mut server, LEFT, [0, 0, 0], Up), ["facing: south"]);
    assert_eq!(hit(&mut server, LEFT, [0, 0, 0], Up), ["half: bottom"]);
    assert_eq!(hit(&mut server, RIGHT, [0, 0, 0], Up), ["half: top"]);
    assert_eq!(hit(&mut server, RIGHT, [0, 0, 0], Up), ["half: bottom"]);
    let stairs = at(&server.world, [0, 0, 0]);
    assert!(
        stairs.starts_with("oak_stairs[facing=south,half=bottom"),
        "{stairs}"
    );
    assert!(hit(&mut server, LEFT, [1, 0, 0], Up)[0].contains("no states"));

    server.configure("tools.cycler-blocks = ['lever']");
    hit(&mut server, RIGHT, [0, 0, 0], Up);
    assert_ne!(at(&server.world, [0, 0, 0]), stairs, "operators may");
    server.denied.push("souledit.tool.cycler.any");
    assert!(hit(&mut server, RIGHT, [0, 0, 0], Up)[0].contains("oak_stairs"));
}

#[test]
fn a_tree_needs_its_ground() {
    let mut server = server("tool-tree");
    put(&mut server.world, [0, 0, 0], "dirt");
    put(&mut server.world, [5, 0, 0], "stone");
    assert!(server.type_line("/tool tree mod:beech")[0].contains("mod:beech"));
    server.type_line("/tree");
    assert_eq!(hit(&mut server, RIGHT, [0, 0, 0], Up), [""; 0]);
    assert_eq!(at(&server.world, [0, 1, 0]), "oak_log[axis=y]");
    assert!(hit(&mut server, RIGHT, [5, 0, 0], Up)[0].contains("does not grow"));
}

#[test]
fn flooding_stays_in_range_and_kind() {
    let mut server = server("tool-floodfill");
    for x in 0..8 {
        put(&mut server.world, [x, 0, 0], "stone");
    }
    put(&mut server.world, [2, 0, 0], "sand");
    put(&mut server.world, [6, 1, 1], "stone");
    server.type_line("/tool flood dirt 3");
    hit(&mut server, RIGHT, [3, 0, 0], Up);
    let row: Vec<_> = (1..8).map(|x| at(&server.world, [x, 0, 0])).collect();
    let expected = ["stone", "sand", "dirt", "dirt", "dirt", "dirt", "stone"];
    assert_eq!(row, expected);
    // Only across an edge.
    assert_eq!(at(&server.world, [6, 1, 1]), "stone");
    server.denied.push(crate::limits::UNRESTRICTED);
    assert!(server.type_line("/tool floodfill dirt 257")[0].contains("256"));
}

#[test]
fn only_floating_trees_are_removed() {
    let mut server = server("tool-deltree");
    server.type_line("/deltree");
    for y in 0..20 {
        put(&mut server.world, [y / 4, y, 0], "oak_log");
    }
    put(&mut server.world, [0, -1, 0], "dirt");
    assert!(hit(&mut server, RIGHT, [0, 0, 0], Up)[0].contains("does not float"));
    assert_eq!(at(&server.world, [0, 0, 0]), "oak_log[axis=y]");
    put(&mut server.world, [0, -1, 0], "air");
    assert_eq!(hit(&mut server, RIGHT, [0, 0, 0], Up), [""; 0]);
    for y in 0..20 {
        assert_eq!(at(&server.world, [y / 4, y, 0]), "air", "{y}");
    }
    put(&mut server.world, [0, 0, 0], "stone");
    assert!(hit(&mut server, RIGHT, [0, 0, 0], Up)[0].contains("no part"));
}

#[test]
fn the_stacker_goes_on_until_something_is_in_its_way() {
    let mut server = server("tool-stacker");
    put(&mut server.world, [0, 0, 0], "stone");
    put(&mut server.world, [4, 0, 0], "dirt");
    server.type_line("/tool stacker");
    hit(&mut server, RIGHT, [0, 0, 0], East);
    let row: Vec<_> = (1..6).map(|x| at(&server.world, [x, 0, 0])).collect();
    assert_eq!(row, ["stone", "stone", "stone", "dirt", "air"]);
    server.type_line("/tool stacker 5 !sand");
    hit(&mut server, RIGHT, [0, 0, 0], Up);
    assert_eq!(at(&server.world, [0, 5, 0]), "stone");
    assert_eq!(at(&server.world, [0, 6, 0]), "air");
}

#[test]
fn building_from_afar_uses_both_buttons() {
    let mut server = server("tool-lrbuild");
    put(&mut server.world, [50, 0, 0], "stone");
    looks_at(&mut server, [50, 0, 0], East);
    server.type_line("/lrbuild air dirt");
    let click = |server: &mut Server, is_left| {
        server.click_as(STICK, Click { is_left, on: None }).unwrap();
        let edit = server.edits.borrow_mut().pop().unwrap();
        carry_out(edit, &mut server.world);
    };
    click(&mut server, RIGHT);
    assert_eq!(at(&server.world, [51, 0, 0]), "dirt");
    click(&mut server, LEFT);
    assert_eq!(at(&server.world, [50, 0, 0]), "air");
    server.sight = None;
    assert!(server.click(STICK)[0].contains("300"));
}

#[test]
fn info_hides_data_from_those_who_may_not_see_it() {
    let mut server = server("tool-info");
    put(&mut server.world, [1, 2, 3], "chest");
    server.type_line("/info");
    let told = hit(&mut server, RIGHT, [1, 2, 3], Up);
    assert!(told[0].starts_with("minecraft:chest[") && told[0].ends_with("at 1, 2, 3"));
    assert_eq!(
        told[1],
        "Light in this block: 15 from the sky, 0 from blocks"
    );
    assert_eq!(told.len(), 5);
    server.denied.push("souledit.nbt");
    assert_eq!(hit(&mut server, RIGHT, [1, 2, 3], Up).len(), 4);
}

#[test]
fn wands_can_be_other_items_and_switched_off() {
    let mut server = server("tool-wands");
    let on = Some((block([1, 2, 3]), Up));
    let left = Click { is_left: LEFT, on };
    let who = |server: &Server, item| taker(item, left, server.sender, &server.state, server);
    server.type_line("/selwand");
    assert!(server.click_as(STICK, left).unwrap()[0].contains("1, 2, 3"));
    looks_at(&mut server, [7, 8, 9], Up);
    server.type_line("/farwand");
    assert!(server.click(STICK)[0].contains("7, 8, 9"));

    assert!(matches!(who(&server, AXE), Some(Taker::Wand(..))));
    assert_eq!(who(&server, COMPASS), Some(Taker::Navigation));
    server.held = Some(AXE);
    assert!(server.type_line("/tool info")[0].contains("wand"));
    assert!(server.type_line("/none")[0].contains("wand is off"));
    assert_eq!(who(&server, AXE), None);
    assert!(server.type_line("/none")[0].contains("no tool"));
    server.type_line("/tool info");
    assert_eq!(who(&server, AXE), Some(Taker::Bound));
    server.type_line("//wand");
    assert!(matches!(who(&server, AXE), Some(Taker::Wand(..))));
    server.held = Some(COMPASS);
    server.type_line("/none");
    assert_eq!(who(&server, COMPASS), None);
    server.type_line("/tool navwand");
    assert_eq!(who(&server, COMPASS), Some(Taker::Navigation));
    server.denied.push("souledit.navigation.jumpto.wand");
    assert_eq!(who(&server, COMPASS), None);
}
