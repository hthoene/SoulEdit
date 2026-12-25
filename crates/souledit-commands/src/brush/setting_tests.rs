//! The rarer settings of a brush: both buttons, targets, the mouse wheel and saved brushes.

use souledit_core::trace::Sight;

use super::terrain_tests::{STICK, click, count, plain, server};
use crate::session::{Scroll, Session};
use crate::testing::Server;
use crate::testing::world::{at, block, carry_out, empty, put, run, select};
use crate::{Click, is_off_hand_brush, scroll};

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
    let held = (server.held, server.off_hand);
    scroll(held, forward, server.sender, &server.state, server).is_some()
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
    at(world, [0, 64, 0])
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
    assert!(server.type_line("/scroll clipboard")[0].contains("one schematic"));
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
        list[1].contains("my walls · set cube 2 stone / set cube 1 sand"),
        "{list:?}"
    );
    server.configure("brush.max-saved = 1");
    assert!(server.type_line("/savebrush b")[0].contains("at most 1"));
    assert!(server.type_line("/deletebrush \"my walls\"")[0].contains("Deleted"));
    assert!(server.type_line("//listbrush")[0].contains("No brush is saved"));
}

#[test]
fn brushes_in_the_off_hand_rest_while_the_main_hand_has_its_own_click() {
    let mut server = server("brush-off-hand");
    let no_item = server.type_line("/size -h 3");
    assert!(no_item[0].contains("off hand first"), "{no_item:?}");
    server.off_hand = Some("minecraft:arrow");
    assert!(server.type_line("/primary -h set cube 1 stone")[0].contains("arrow"));
    server.type_line("/brush set cube 1 sand");
    server.type_line("/size 0 -h");
    server.type_line("/material -h glass");
    server.type_line("/target 3 -h");
    server.type_line("/targetoffset -5 -h");
    let binding = |server: &Server, item: &str| {
        let session = server.state.sessions.get(server.sender);
        session.with(|session| session.bindings[item].clone())
    };
    let off = binding(&server, "minecraft:arrow");
    assert_eq!((&*off.line, off.target_offset), ("cube 0 glass", -5));
    let main = binding(&server, STICK);
    assert_eq!((&*main.line, main.target_offset), ("cube 1 sand", 0));

    let works = |server: &Server| {
        let (main, off) = (server.held, server.off_hand.unwrap());
        is_off_hand_brush(main, off, server.sender, &server.state, server)
    };
    assert!(!works(&server), "the stick has a brush");
    server.held = None;
    assert!(works(&server));
    for (item, is_free) in [
        ("minecraft:feather", true),
        ("minecraft:wooden_axe", false),
        ("minecraft:compass", false),
    ] {
        server.held = Some(item);
        assert_eq!(works(&server), is_free, "{item}");
    }
    server.type_line("/toggleeditwand");
    server.held = Some("minecraft:wooden_axe");
    assert!(works(&server), "the wand is an axe now");
    // Whatever places a block does so.
    server.items = vec![("weapon.mainhand", "dirt")];
    assert!(!works(&server));
    server.items.clear();

    server.type_line("/scroll size -h");
    assert!(turn(&server, true));
    assert_eq!(binding(&server, "minecraft:arrow").line, "cube 1 glass");
    server.held = Some(STICK);
    assert!(!turn(&server, true), "the stick has the wheel");
    assert!(server.type_line("/brush none -h")[0].contains("arrow"));
    server.held = None;
    assert!(!works(&server));
}

#[test]
fn a_brush_can_work_above_its_target() {
    let mut server = server("brush-target-offset");
    server.type_line("/brush set cube 0 stone");
    let mut world = plain();
    for (line, told, height) in [
        ("/targetoffset 3", "3 blocks above", 66),
        ("/targetoffset -2", "2 blocks below", 61),
        ("/targetoffset", "again", 63),
    ] {
        assert!(server.type_line(line)[0].contains(told), "{line}");
        click(&mut server, &mut world, [0, 63, 0]);
        assert_eq!(at(&world, [0, height, 0]), "stone", "{line}");
    }
}

#[test]
fn the_wheel_goes_through_schematics() {
    let mut server = server("brush-wheel-schematics");
    for (name, kind) in [("a", "stone"), ("b", "sand")] {
        let mut world = empty();
        put(&mut world, [10, 64, -5], kind);
        select(&server, [10, 64, -5], [10, 64, -5]);
        run(&server, &mut world, "//copy");
        let saved = server.type_line(&format!("/schem save houses/{name}"));
        assert!(saved[0].contains("saved"), "{saved:?}");
    }
    server.type_line("/brush sphere stone");
    assert!(server.type_line("/scroll clipboard houses")[0].contains("no schematic"));
    for brush in ["clipboard", "copypaste"] {
        // What was copied is needed to bind the first one.
        server.type_line("/schem load houses/a");
        server = server.again();
        server.type_line(&format!("/brush {brush}"));
        let gone = server.type_line("/scroll clipboard towns");
        assert!(gone[0].contains("towns"), "{gone:?}");
        assert!(!turn(&server, true), "it still changes the slot");
        let read = server.type_line("/scroll clipboard houses");
        assert!(read[0].contains("these schematics"), "{read:?}");
        for (forward, state) in [
            (true, "stone"),
            (true, "sand"),
            (true, "stone"),
            (false, "sand"),
        ] {
            assert!(turn(&server, forward));
            assert_eq!(right(&mut server, state), 1, "{brush} {state}");
        }
        // As after a restart: only what the file of the session holds is there.
        let session = server.state.sessions.get(server.sender);
        session.change(|session| {
            let saved = session.bindings[STICK].to_save();
            session.bindings.insert(STICK.to_owned(), saved);
            session.set_clipboard(None);
        });
        assert!(server.type_line("/mask air")[0].contains("only changes"));
        server.type_line("/mask");
        let mut world = plain();
        let told = click(&mut server, &mut world, [0, 63, 0]);
        assert!(told[0].contains("once more"), "{told:?}");
        assert_eq!(right(&mut server, "sand"), 1);
    }
}

#[test]
fn brushes_can_be_saved_for_everybody() {
    let mut server = server("brush-presets-global");
    server.type_line("/brush set cube 0 stone");
    assert!(server.type_line("/savebrush dot -g")[0].contains("for everybody"));
    assert!(server.type_line("/savebrush dot -g")[0].contains("-f"));
    server.type_line("/brush set cube 0 sand");
    assert!(server.type_line("/loadbrush dot")[0].contains("dot"));
    assert_eq!(right(&mut server, "stone"), 1);
    // The player's own comes first.
    server.type_line("/brush set cube 0 sand");
    server.type_line("/savebrush dot");
    server.type_line("/savebrush zoo");
    server.type_line("/loadbrush dot");
    assert_eq!(right(&mut server, "sand"), 1);

    let session = server.state.sessions.get(server.sender);
    session.change(|session| {
        session.presets.get_mut("dot").unwrap().saved_ms = 5;
        session.presets.get_mut("zoo").unwrap().saved_ms = 7;
    });
    let names = |line: &str| {
        let list = server.type_line(line);
        let names = list.iter().skip(1);
        let names = names.filter_map(|line| line.split([' ', ':']).next());
        names.map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(names("//listbrush"), ["dot", "dot", "zoo"]);
    assert_eq!(names("//listbrush mine -d"), ["dot", "zoo"]);
    assert_eq!(names("//listbrush mine -n"), ["zoo", "dot"]);
    assert_eq!(names("//listbrush global"), ["dot"]);

    server.denied.push("souledit.brush.preset.global");
    assert!(server.type_line("/savebrush other -g")[0].contains("may not"));
    assert!(server.type_line("/deletebrush dot -g")[0].contains("may not"));
    server.denied.clear();
    server.configure("brush.max-shared = 1");
    assert!(server.type_line("/savebrush other -g")[0].contains("At most 1"));
    assert!(server.type_line("/deletebrush dot -g")[0].contains("everybody"));
    assert!(server.type_line("//listbrush global")[0].contains("No brush is saved"));
    assert!(server.type_line("/loadbrush dot")[0].contains("dot"));
}

#[test]
fn bindings_of_the_first_version_are_read() {
    let binding = r#"{"brush":"set","line":"cube 1 stone","mask":"dirt","source-mask":null,
        "trace-mask":null,"range":40,"target":"side","scroll":{"pattern":["sand"]},
        "secondary":{"brush":"sphere","line":"sand 2"},"is-secondary-set":true}"#;
    let json = format!(r#"{{"bindings":{{"{STICK}":{binding}}},"presets":{{"a":{binding}}}}}"#);
    let session: Session = serde_json::from_str(&json).unwrap();
    let (bound, saved) = (&session.bindings[STICK], &session.presets["a"]);
    for binding in [bound, &saved.binding] {
        assert_eq!((binding.range, binding.target_offset), (Some(40), 0));
        assert_eq!(binding.scroll, Scroll::Pattern(vec!["sand".to_owned()]));
        assert_eq!(binding.secondary.as_ref().unwrap().line, "sand 2");
    }
    assert_eq!(saved.saved_ms, 0);
    let again = serde_json::to_string(&session).unwrap();
    let again: Session = serde_json::from_str(&again).unwrap();
    assert_eq!(again.presets["a"].binding.line, "cube 1 stone");
}
