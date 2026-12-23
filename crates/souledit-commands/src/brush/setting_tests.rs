//! The rarer settings of a brush: both buttons, targets, the mouse wheel and saved brushes.

use souledit_core::trace::Sight;

use super::terrain_tests::{STICK, click, count, plain, server};
use crate::testing::Server;
use crate::testing::world::{block, carry_out, put};
use crate::{Click, scroll};

/// What a left click does to a plain: how many blocks become this one.
fn left(server: &mut Server, state: &str) -> usize {
    let mut world = plain();
    let made = Click {
        is_left: true,
        on: None,
    };
    server.click_as(STICK, made).unwrap();
    if let Some(edit) = server.edits.borrow_mut().pop() {
        carry_out(edit, &mut world);
    }
    count(&world, state)
}

fn right(server: &mut Server, state: &str) -> usize {
    let mut world = plain();
    click(server, &mut world, [0, 63, 0]);
    count(&world, state)
}

/// Turns the wheel by a step.
fn turn(server: &Server, forward: bool) -> bool {
    scroll(STICK, forward, server.sender, &server.state, server).is_some()
}

#[test]
fn each_button_can_have_a_brush() {
    let mut server = server("brush-buttons");
    assert!(server.type_line("/primary")[0].contains("no brush"));
    assert!(server.type_line("/secondary set cube 1 sand")[0].contains("left button"));
    assert_eq!(right(&mut server, "sand"), 0);
    assert_eq!(left(&mut server, "sand"), 27);
    assert!(server.type_line("/br primary set cube 1 stone")[0].contains("right button"));
    server.type_line("/size 0");
    assert_eq!(
        (left(&mut server, "sand"), right(&mut server, "stone")),
        (27, 1)
    );
    server.type_line("/secondary");
    server.type_line("/size 2");
    assert_eq!(
        (left(&mut server, "sand"), right(&mut server, "stone")),
        (125, 1)
    );

    let fault = server.type_line("/primary set cube 1 stoone");
    assert!(fault[1].contains("stoone ← here"), "{fault:?}");
    assert!(server.type_line("/primary spere stone")[0].contains("no brush spere"));
    assert!(server.type_line("/secondary copypaste")[0].contains("both buttons"));
    // A brush for both buttons takes the place of the two.
    server.type_line("/brush set cube 0 glass");
    assert_eq!(
        (left(&mut server, "glass"), right(&mut server, "glass")),
        (0, 1)
    );
    server.denied.push("souledit.brush.set");
    assert!(server.type_line("/primary set cube 1 stone")[0].contains("no brush set"));
}

#[test]
fn a_brush_places_only_what_it_may() {
    let mut server = server("brush-smask");
    server.type_line("/brush set cube 1 \"50%stone,50%sand\"");
    server.type_line("/smask stone");
    let mut world = plain();
    click(&mut server, &mut world, [0, 63, 0]);
    assert!(count(&world, "stone") > 0);
    assert_eq!(count(&world, "sand"), 0);
    server.type_line("/smask");
    let mut world = plain();
    click(&mut server, &mut world, [0, 63, 0]);
    assert_eq!(count(&world, "sand") + count(&world, "stone"), 27);
}

#[test]
fn the_view_can_mean_other_places() {
    let mut server = server("brush-target");
    server.type_line("/brush set cube 0 stone");
    assert!(server.type_line("/target 3")[0].contains("in front of"));
    let mut world = plain();
    click(&mut server, &mut world, [0, 63, 0]);
    assert_eq!(world_at(&world), "stone");
    // Level, so half of the range.
    server.type_line("/range 40");
    assert!(server.type_line("/target 1")[0].contains("higher you look"));
    server.click(STICK);
    assert_eq!(server.looked.take().unwrap().0, 20);
    // The player's feet are at y = 64, and the ground is ten blocks below.
    put(&mut server.world, [10, 53, -5], "stone");
    assert!(server.type_line("/target")[0].contains("above the ground"));
    server.click(STICK);
    assert_eq!(server.looked.take().unwrap().0, 10);
    server.type_line("/target");
    assert!(server.type_line("/target")[0].contains("Target 0"));
}

fn world_at(world: &souledit_core::sim::SimWorld) -> String {
    crate::testing::world::at(world, [0, 64, 0])
}

#[test]
fn the_wheel_changes_the_brush() {
    let mut server = server("brush-wheel");
    server.type_line("/brush set cube 1 stone");
    assert!(!turn(&server, true), "it changes the slot");
    server.type_line("/scroll size");
    assert!(turn(&server, true));
    assert_eq!(right(&mut server, "stone"), 125);
    for _ in 0..4 {
        turn(&server, false);
    }
    assert_eq!(right(&mut server, "stone"), 1);
    assert!(server.type_line("/scroll pattern")[0].contains("Type the patterns"));
    assert!(server.type_line("/scroll size 5")[0].contains("Only pattern"));
    assert!(server.type_line("/scroll pattern sand stoone")[0].contains("stoone"));
    server.type_line("/scroll pattern sand glass stone");
    for state in ["sand", "glass", "stone"] {
        turn(&server, true);
        assert_eq!(right(&mut server, state), 1, "{state}");
    }
    server.type_line("/scroll mask dirt sand");
    turn(&server, false);
    assert_eq!(right(&mut server, "stone"), 0);
    turn(&server, true);
    assert_eq!(right(&mut server, "stone"), 1);
    server.type_line("/scroll range");
    turn(&server, false);
    server.click(STICK);
    assert_eq!(server.looked.take().unwrap().0, 299);
    server.type_line("/scroll none");
    assert!(!turn(&server, true));
    server.type_line("/brush smooth");
    assert!(server.type_line("/scroll pattern sand")[0].contains("no pattern"));
}

#[test]
fn brushes_are_saved_with_their_settings() {
    let mut server = server("brush-presets");
    assert!(server.type_line("/savebrush a")[0].contains("no brush"));
    server.type_line("/primary set cube 2 stone");
    server.type_line("/secondary set cube 1 sand");
    server.type_line("/mask dirt");
    assert!(server.type_line("/savebrush \"my walls\"")[0].contains("my walls"));
    assert!(server.type_line("/savebrush \"my walls\"")[0].contains("-f"));
    assert!(server.type_line("/savebrush \"my walls\" -f")[0].contains("Saved"));
    server.type_line("/brush none");
    assert!(server.type_line("/loadbrush other")[0].contains("other"));
    server = server.again();
    assert!(server.type_line("/loadbrush \"my walls\"")[0].contains(STICK));
    // The mask belongs to the left button, and two of three layers are dirt.
    assert_eq!(right(&mut server, "stone"), 125);
    server.sight = Some(Sight {
        at: block([0, 63, 0]),
        ..server.sight.unwrap()
    });
    assert_eq!(left(&mut server, "sand"), 18);
    let list = server.type_line("//listbrush WALL");
    assert!(
        list[1].contains("my walls: set cube 2 stone / set cube 1 sand"),
        "{list:?}"
    );
    server.configure("brush.max-saved = 1");
    assert!(server.type_line("/savebrush b")[0].contains("at most 1"));
    assert!(server.type_line("/deletebrush \"my walls\"")[0].contains("Deleted"));
    assert!(server.type_line("//listbrush")[0].contains("No brush is saved"));
}
