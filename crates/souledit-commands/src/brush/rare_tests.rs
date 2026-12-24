//! What a click with each of the rare brushes leaves in the world.

use souledit_core::common::pos::BlockPos;
use souledit_core::sim::SimWorld;
use souledit_core::trace::Sight;
use souledit_core::world::OldWorld as _;

use super::terrain_tests::{STICK, brush, click, count, plain, server};
use crate::testing::Server;
use crate::testing::world::{at, block, carry_out, empty, put, run, select};
use crate::{Click, CommandsAt};

/// The dirt of [`plain`].
const DIRT: usize = 25 * 25 * 8;

/// A PNG file with one column of two pixels, the upper one white and the other black.
const HALF: &[u8] = b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x01\x00\x00\x00\x02\x08\x00\x00\x00\x00\xbc\xea\xe9\xfb\x00\x00\x00\x0c\x49\x44\x41\x54\x78\xda\x63\xf8\xcf\xc0\x00\x00\x03\x01\x01\x00\xf7\x03\x41\x43\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";

/// Binds a brush to a player who looks at dirt on a plain, clicks once and answers the world.
fn after(server: &mut Server, line: &str) -> SimWorld {
    let mut world = plain();
    brush(server, &mut world, line, [0, 63, 0]);
    world
}

/// Clicks with the left button.
fn left(server: &mut Server, world: &mut SimWorld, target: [i32; 3]) -> Vec<String> {
    server.sight = Some(Sight {
        at: block(target),
        before: block(target).offset([0, 1, 0]),
        state: Some(world.state(block(target)).unwrap()),
        is_hit: true,
    });
    let made = Click {
        is_left: true,
        on: None,
    };
    let told = server.click_as(STICK, made).unwrap();
    let edit = server.edits.borrow_mut().pop();
    edit.map_or(told, |edit| {
        assert!(edit.recording.is_none() && !edit.generate, "it only reads");
        carry_out(edit, world)
    })
}

#[test]
fn snow_covers_the_ground() {
    let mut server = server("brush-snow");
    let world = after(&mut server, "/brush snow cyl 2");
    assert_eq!(at(&world, [0, 64, 0]), "snow[layers=1]");
    let covered = count(&world, "snow[layers=1]");
    assert!((13..=25).contains(&covered), "{covered}");
    let mut world = after(&mut server, "/brush snow cube 2 -s");
    click(&mut server, &mut world, [0, 63, 0]);
    assert_eq!(count(&world, "snow[layers=2]"), 25);
    let mut world = plain();
    put(&mut world, [0, 64, 0], "dirt");
    brush(&mut server, &mut world, "/brush snowsmooth 5 2", [0, 63, 0]);
    assert!(count(&world, "snow[layers=1]") + count(&world, "snow_block") > 0);
}

#[test]
fn a_formula_moves_blocks() {
    let mut server = server("brush-deform");
    // Each block comes from one below it, so by itself it raises the ground.
    let world = after(&mut server, "/brush deform cube 2");
    assert_eq!(count(&world, "dirt"), DIRT + 25);
    let world = after(&mut server, "/brush deform cube 2 y+=1");
    assert_eq!(count(&world, "dirt"), DIRT - 25);
    assert!(server.type_line("/brush deform cube 2 y+=")[0].len() > 3);
}

#[test]
fn round_shapes_stand_as_they_should() {
    let mut server = server("brush-round");
    // The player looks south.
    let mut world = empty();
    brush(&mut server, &mut world, "/brush circle stone 3", [0, 64, 0]);
    assert_eq!(at(&world, [3, 64, 0]), "stone");
    assert_eq!(at(&world, [0, 67, 0]), "stone");
    assert_eq!(at(&world, [0, 64, 1]), "air");
    let disc = count(&world, "stone");
    let mut world = empty();
    brush(
        &mut server,
        &mut world,
        "/brush rock stone 6 100 30 50",
        [0, 64, 0],
    );
    let rock = count(&world, "stone");
    let mut hollow = empty();
    brush(
        &mut server,
        &mut hollow,
        "/brush rock stone 6 -h",
        [0, 64, 0],
    );
    assert!(
        disc < 40 && rock > 300 && count(&hollow, "stone") < rock,
        "{disc} {rock}"
    );
    assert_eq!(at(&world, [0, 64, 0]), "stone");
    assert_eq!(at(&hollow, [0, 64, 0]), "air");
}

#[test]
fn ropes_hang_and_curves_follow_the_ground() {
    let mut server = server("brush-ropes");
    let mut world = empty();
    server.type_line("/brush catenary stone 1.5");
    assert!(click(&mut server, &mut world, [-8, 80, 0])[0].contains("starts here"));
    click(&mut server, &mut world, [8, 80, 0]);
    assert_eq!(at(&world, [-8, 80, 0]), "stone");
    assert_eq!(at(&world, [0, 80, 0]), "air");
    assert!((72..80).any(|y| at(&world, [0, y, 0]) == "stone"));

    let mut world = plain();
    put(&mut world, [0, 64, 0], "dirt");
    server.type_line("/brush sspl stone");
    for x in [-5, 5, 5] {
        click(&mut server, &mut world, [x, 63, 0]);
    }
    assert_eq!(at(&world, [0, 64, 0]), "stone");
    assert_eq!(at(&world, [0, 63, 0]), "dirt");
    assert_eq!(at(&world, [3, 63, 0]), "stone");
    assert_eq!(count(&world, "stone"), 11);
}

#[test]
fn what_is_connected_is_replaced() {
    let mut server = server("brush-recursive");
    let mut world = plain();
    for x in -2..=2 {
        put(&mut world, [x, 63, 0], "sand");
    }
    put(&mut world, [4, 63, 0], "sand");
    brush(
        &mut server,
        &mut world,
        "/brush recursive stone 6",
        [0, 63, 0],
    );
    assert_eq!((count(&world, "stone"), count(&world, "sand")), (5, 1));
    // With a mask it goes along what matches.
    server.type_line("/mask dirt,stone");
    click(&mut server, &mut world, [0, 63, 0]);
    assert!(count(&world, "stone") > 300);
    assert_eq!(count(&world, "sand"), 1);
}

#[test]
fn the_surface_gets_layers_and_cracks() {
    let mut server = server("brush-layers");
    let world = after(&mut server, "/brush layer 3 stone,sand,glass");
    for (y, state) in [(63, "stone"), (62, "sand"), (61, "glass"), (60, "dirt")] {
        assert_eq!(at(&world, [0, y, 0]), state);
    }
    let world = after(&mut server, "/brush shatter stone 8 6");
    let cracks = count(&world, "stone");
    assert!((10..150).contains(&cracks), "{cracks}");
    assert_eq!(count(&world, "stone") + count(&world, "dirt"), DIRT);
}

#[test]
fn terrain_comes_to_the_player() {
    let mut server = server("brush-pull");
    // The player looks south, so the wall comes to the north.
    let mut world = empty();
    for (x, y) in (-9..=9).flat_map(|x| (56..=74).map(move |y| (x, y))) {
        for z in 5..10 {
            put(&mut world, [x, y, z], "stone");
        }
    }
    brush(&mut server, &mut world, "/brush pull 6", [0, 65, 5]);
    assert_eq!(at(&world, [0, 65, 4]), "stone");
    assert_eq!(at(&world, [8, 65, 4]), "air");
}

#[test]
fn images_give_the_ground_its_height() {
    let mut server = server("brush-heightmap");
    assert!(server.type_line("/brush heightmap half")[0].contains("no image half"));
    assert!(server.type_line("/size 3")[0].contains("no brush"));
    assert!(server.type_line("/brush heightmap http://x/y.png")[0].contains("internet"));
    server.write("heightmaps/half.png", HALF);
    let world = after(&mut server, "/brush heightmap half 5 4");
    assert_eq!(at(&world, [0, 67, -5]), "dirt");
    assert_eq!(at(&world, [0, 68, -5]), "air");
    assert_eq!(at(&world, [0, 64, 5]), "air");
    // Only up to the height above the target.
    let mut filled = world.clone();
    brush(
        &mut server,
        &mut filled,
        "/brush heightmap half.png 5 4 -f",
        [0, 63, 0],
    );
    assert_eq!(count(&filled, "dirt"), count(&world, "dirt"));
    let world = after(&mut server, "/brush heightmap half 5 4 -e");
    assert_eq!(at(&world, [0, 60, -5]), "air");
    assert_eq!(at(&world, [0, 59, -5]), "dirt");
    // After a restart the first click reads the image again.
    let session = server.state.sessions.get(server.sender);
    session.change(|session| session.bindings.get_mut(STICK).unwrap().loaded = None);
    let mut world = plain();
    assert!(click(&mut server, &mut world, [0, 63, 0])[0].contains("Click once more"));
    assert_eq!(count(&world, "dirt"), DIRT);
    click(&mut server, &mut world, [0, 63, 0]);
    assert!(count(&world, "dirt") < DIRT);
    server.write("heightmaps/bad.png", "no image");
    assert!(server.type_line("/brush stencil stone 5 bad")[0].contains("cannot be read"));
    assert!(
        server.type_line("/size 5")[0].contains("radius 5"),
        "the old brush is back"
    );
}

#[test]
fn hills_rise_and_terrain_becomes_level() {
    let mut server = server("brush-height");
    let world = after(&mut server, "/brush height 5 1 -s");
    assert_eq!(at(&world, [0, 68, 0]), "dirt");
    assert_eq!(at(&world, [0, 69, 0]), "air");
    assert_eq!(at(&world, [6, 64, 0]), "air");
    let world = after(&mut server, "/brush height 5 -1");
    assert!(count(&world, "dirt") < DIRT - 50);
    let mut world = plain();
    for (x, z) in (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
        put(&mut world, [x, 64, z], "dirt");
        put(&mut world, [x, 65, z], "dirt");
    }
    let mut cliff = world.clone();
    brush(&mut server, &mut world, "/brush flatten 6 -s", [0, 63, 0]);
    brush(&mut server, &mut cliff, "/brush cliff 6 -s", [0, 63, 0]);
    for (x, soft, steep) in [(0, "air", "air"), (5, "dirt", "air"), (8, "dirt", "dirt")] {
        assert_eq!(at(&world, [x, 64, 0]), soft, "{x}");
        assert_eq!(at(&cliff, [x, 64, 0]), steep, "{x}");
    }
}

#[test]
fn images_are_painted() {
    let mut server = server("brush-stencil");
    server.write("heightmaps/half.png", HALF);
    let world = after(&mut server, "/brush stencil stone 5 half -w");
    assert_eq!(at(&world, [0, 63, -4]), "stone");
    assert_eq!(at(&world, [0, 63, 4]), "dirt");
    let turned = after(&mut server, "/brush stencil stone 5 half 180 -w");
    assert_eq!(at(&turned, [0, 63, 4]), "stone");
    assert_eq!(count(&turned, "stone"), count(&world, "stone"));
    let all = after(&mut server, "/brush stencil stone 5");
    assert!(count(&all, "stone") > 60);
}

#[test]
fn paint_and_apply_do_more_than_set_blocks() {
    let mut server = server("brush-paint");
    let all = after(&mut server, "/brush apply cube 1 set stone");
    assert_eq!(count(&all, "stone"), 27);
    let painted = after(&mut server, "/brush paint cube 1 set stone");
    assert_eq!(count(&painted, "stone"), 9);
    let some = after(&mut server, "/brush paint cube 6 50 set stone");
    assert!((50..120).contains(&count(&some, "stone")));
    let trees = after(&mut server, "/brush apply cyl 3 forest oak");
    assert!(count(&trees, "oak_log") > 20);
    let fault = server.type_line("/brush paint cube 1 set stoone");
    assert!(fault[1].contains("stoone ← here"), "{fault:?}");
    assert!(server.type_line("/brush apply cube 1 item bone_meal")[0].contains("set, forest"));
    assert!(server.type_line("/brush apply cube 1 set")[0].contains("set"));
}

/// Copies a wall two blocks high and three wide along x.
fn copy_wall(server: &Server) {
    let mut world = empty();
    for x in 0..3 {
        put(&mut world, [x, 64, 0], "stone");
        put(&mut world, [x, 65, 0], "sand");
    }
    select(server, [0, 64, 0], [2, 65, 0]);
    run(server, &mut world, "//copy");
}

#[test]
fn the_clipboard_goes_along_a_curve() {
    let mut server = server("brush-sweep");
    assert!(server.type_line("/brush sweep")[0].contains("//copy"));
    copy_wall(&server);
    // Along x, so the wall turns.
    let mut world = plain();
    server.type_line("/brush sweep");
    for x in [-5, 5, 5] {
        click(&mut server, &mut world, [x, 63, 0]);
    }
    assert_eq!((count(&world, "stone"), count(&world, "sand")), (33, 33));
    assert_eq!(at(&world, [-5, 64, 1]), "stone");
    let mut world = plain();
    server.type_line("/brush sweep 2");
    for z in [-5, 5, 5] {
        click(&mut server, &mut world, [0, 63, z]);
    }
    assert_eq!(count(&world, "stone"), 6);
    assert_eq!(at(&world, [1, 65, 5]), "sand");
}

#[test]
fn an_object_is_copied_with_the_other_button() {
    let mut server = server("brush-copypaste");
    let mut world = plain();
    for y in 64..67 {
        put(&mut world, [-8, y, 0], "oak_log");
    }
    put(&mut world, [-7, 66, 0], "sand");
    put(&mut world, [-6, 66, 0], "sand");
    server.type_line("/brush copypaste 1");
    assert!(click(&mut server, &mut world, [4, 63, 0])[0].contains("Left click"));
    // The ground is a step away from the log as well.
    assert!(left(&mut server, &mut world, [-8, 64, 0])[0].contains("Copied 13 blocks"));
    click(&mut server, &mut world, [4, 63, 0]);
    assert_eq!(at(&world, [4, 66, 0]), "oak_log[axis=y]");
    assert_eq!((count(&world, "oak_log"), count(&world, "sand")), (6, 3));
    server.sneaking = true;
    assert!(click(&mut server, &mut world, [4, 63, 0])[0].contains("forgotten"));
    server.sneaking = false;
    assert!(click(&mut server, &mut world, [4, 63, 0])[0].contains("Left click"));
}

#[test]
fn schematics_stand_on_the_surface() {
    let mut server = server("brush-schematics");
    server.state.start(std::time::SystemTime::now()).unwrap();
    copy_wall(&server);
    assert!(server.type_line("/schem save houses/wall")[0].contains("saved"));
    for name in ["houses/", "houses/wall"] {
        let line = format!("/brush populateschematic dirt {name} 8 1");
        let world = after(&mut server, &line);
        assert_eq!(
            (count(&world, "stone"), count(&world, "sand")),
            (3, 3),
            "{name}"
        );
        assert_eq!(count(&world, "dirt"), DIRT);
    }
    let gone = server.type_line("/brush popschem dirt towns");
    assert!(gone[0].contains("towns"), "{gone:?}");
    server.configure("brush.max-schematics = 1");
    server.type_line("/schem save houses/other");
    let many = server.type_line("/brush popschem dirt houses");
    assert!(many[0].contains("at most 1"), "{many:?}");
}

#[test]
fn commands_run_at_the_target() {
    let mut server = server("brush-command");
    let mut world = plain();
    server.world = plain();
    server.type_line("/brush command 2 //set stone; /say {x} {y} {z} {world} {size};");
    click(&mut server, &mut world, [1, 63, -2]);
    let around = |at: BlockPos, by| souledit_core::common::pos::BlockBox::new(at, at).grown(by);
    assert_eq!(
        server.commands.take(),
        [CommandsAt {
            world: "minecraft:overworld".to_owned(),
            area: around(BlockPos::new(1, 63, -2), 2),
            lines: vec![
                "/set stone".to_owned(),
                "say 1 63 -2 minecraft:overworld 2".to_owned()
            ],
        }]
    );
    server.type_line("/brush scmd 6 4 say {y}");
    click(&mut server, &mut world, [0, 65, 0]);
    let all = server.commands.take();
    assert_eq!(all.len(), 4);
    assert!(all.iter().all(|at| at.lines == ["say 63"]), "{all:?}");
    assert!(server.edits.borrow().is_empty());
    server.configure("brush.max-commands = 3");
    assert!(server.type_line("/brush scmd 6 4 say hi")[0].contains("at most 3"));
}
