//! What a player sees of the next click before it.

use souledit_core::common::pos::BlockBox;
use souledit_core::sim::{SimWorld, states};
use souledit_core::trace::Sight;
use souledit_core::world::OldWorld as _;

use super::terrain_tests::{STICK, click, count, plain, server};
use crate::preview::{Next, Watch};
use crate::session::{Preview, Session};
use crate::testing::Server;
use crate::testing::world::{block, carry_out, put, run, select};
use crate::{NewEdit, scroll};

const TARGET: [i32; 3] = [0, 63, 0];

pub(super) fn aims(server: &mut Server, at: [i32; 3]) {
    server.sight = Some(Sight {
        at: block(at),
        before: block(at).offset([0, 1, 0]),
        state: Some(states().parse("dirt").unwrap()),
        is_hit: true,
    });
}

fn look(server: &Server, watch: &mut Watch) -> Next {
    watch.look(server.sender, &server.state, 0, server)
}

/// The edit that a look shows, or its target.
#[track_caller]
fn shown(server: &Server, watch: &mut Watch) -> Result<NewEdit, [i32; 3]> {
    match look(server, watch) {
        Next::Edit(edit, _) => Ok(*edit),
        Next::Target(at) => Err([at.x, at.y, at.z]),
        other => panic!("{other:?}"),
    }
}

fn is_same(one: &SimWorld, two: &SimWorld) -> bool {
    let area = BlockBox::new(block([-16, 32, -16]), block([15, 95, 15]));
    let mut sections = area
        .chunks()
        .flat_map(|chunk| (2..=5).map(move |y| chunk.section(y)));
    sections.all(|at| one.section(at).unwrap().blocks == two.section(at).unwrap().blocks)
}

/// Ground on which every brush finds something to do.
fn uneven() -> SimWorld {
    let mut world = plain();
    for at in [[0, 64, 1], [1, 64, 0], [1, 65, 0], [-2, 64, -1]] {
        put(&mut world, at, "dirt");
    }
    world
}

#[test]
fn the_preview_is_what_the_click_changes() {
    let mut server = server("preview-click");
    select(&server, [-3, 60, -3], [3, 64, 3]);
    for (number, (brush, settings)) in [
        ("sphere 50%stone,50%sand 3", &[][..]),
        ("splatter stone,sand 5 2 40", &[]),
        ("circle stone,sand 4", &[]),
        ("shatter stone 6 3", &[]),
        ("set cube 2 stone,sand", &["/mask %60", "/smask stone"]),
        (
            "sphere stone,sand 2",
            &["/transform #spread[3][3][3]", "/targetoffset 2"],
        ),
        (
            "sphere stone,sand 2",
            &["//gmask %50", "//gtransform #spread[2][2][2]"],
        ),
        ("sphere #buffer[stone] 3", &["//gmask", "//gtransform"]),
        ("pull 5", &[]),
        ("smooth 3 2", &[]),
    ]
    .into_iter()
    .enumerate()
    {
        let bound = server.type_line(&format!("/brush {brush}"));
        assert!(bound[0].contains("is now the brush"), "{brush}: {bound:?}");
        for line in settings {
            server.type_line(line);
        }
        server.type_line("/visualize 2");
        let mut last = None;
        for click_number in 0..3 {
            aims(&mut server, TARGET);
            server.seed.set(1000 * number as u64 + click_number);
            server = server.again();
            let mut watch = Watch::default();
            let (mut seen, mut clicked) = (uneven(), uneven());
            carry_out(shown(&server, &mut watch).unwrap(), &mut seen);
            // Whoever looks again sees the same, whatever the server would choose by itself.
            server.seed.set(7);
            server = server.again();
            let mut again = uneven();
            carry_out(shown(&server, &mut Watch::default()).unwrap(), &mut again);
            assert!(is_same(&seen, &again), "{brush}: two looks");

            server.seed.set(8);
            server = server.again();
            click(&mut server, &mut clicked, TARGET);
            assert!(is_same(&seen, &clicked), "{brush} {settings:?}");
            let is_done = brush.contains("#buffer") && click_number > 0;
            assert_eq!(is_same(&clicked, &uneven()), is_done, "{brush}");
            if brush.starts_with("sphere 50%") {
                assert!(
                    last.is_none_or(|last| !is_same(&last, &clicked)),
                    "new choices"
                );
            }
            last = Some(clicked);
        }
    }
}

#[test]
fn whole_builds_are_seen_as_the_click_places_them() {
    let mut server = server("preview-builds");
    let mut world = plain();
    // Where the player stands.
    put(&mut world, [10, 64, -5], "red_wool");
    put(&mut world, [10, 66, -4], "white_wool");
    select(&server, [10, 64, -5], [10, 66, -4]);
    run(&server, &mut world, "//copy");
    server = server.again();
    server.type_line("/schem save posts/one");
    for pattern in ["#fullcopy[#copy][true][true]", "#fullcopy[posts/one][true]"] {
        let bound = server.type_line(&format!("/brush scatter {pattern} 6 7 2"));
        assert!(bound[0].contains("is now the brush"), "{bound:?}");
        server.type_line("/visualize 2");
        // The first look at a file reads it, the second one has it.
        for _ in 0..2 {
            aims(&mut server, TARGET);
            server = server.again();
            let (mut seen, mut clicked) = (plain(), plain());
            let edit = shown(&server, &mut Watch::default()).unwrap();
            carry_out(edit, &mut seen);
            assert!(count(&seen, "white_wool") > 3, "{pattern}");
            click(&mut server, &mut clicked, TARGET);
            assert!(is_same(&seen, &clicked), "{pattern}");
        }
    }
}

#[test]
fn only_what_matters_is_made_out_anew() {
    let mut server = server("preview-look");
    let mut watch = Watch::default();
    assert!(matches!(look(&server, &mut watch), Next::Off));
    server.type_line("/brush sphere stone 2");
    assert!(matches!(look(&server, &mut watch), Next::Off));
    server.type_line("/vis 2");
    aims(&mut server, TARGET);
    server = server.again();
    let mut world = plain();
    carry_out(shown(&server, &mut watch).unwrap(), &mut world);
    assert!(count(&world, "stone") > 20);
    for _ in 0..3 {
        assert!(matches!(look(&server, &mut watch), Next::Same));
    }
    // After an edit of the world.
    let next = watch.look(server.sender, &server.state, 1, &server);
    assert!(matches!(next, Next::Edit(..)));
    assert!(matches!(look(&server, &mut watch), Next::Edit(..)));

    aims(&mut server, [1, 63, 0]);
    assert!(matches!(look(&server, &mut watch), Next::Edit(..)));
    server = server.again();
    server.type_line("/size 1");
    assert!(matches!(look(&server, &mut watch), Next::Edit(..)));
    server.click(STICK);
    server = server.again();
    assert!(matches!(look(&server, &mut watch), Next::Edit(..)));
    server.held = Some("minecraft:bone");
    assert!(matches!(look(&server, &mut watch), Next::Nothing));
    assert!(matches!(look(&server, &mut watch), Next::Same));
    server.off_hand = Some(STICK);
    assert!(matches!(look(&server, &mut watch), Next::Edit(..)));
    server.held = Some(STICK);
    server.sight = None;
    assert!(matches!(look(&server, &mut watch), Next::Nothing));
    assert!(matches!(look(&server, &mut watch), Next::Same));
    aims(&mut server, TARGET);
    server.denied.push("souledit.brush.sphere");
    server = server.again();
    assert!(matches!(look(&server, &mut watch), Next::Nothing));
    server.denied.clear();
    server.type_line("/none");
    assert!(matches!(look(&server, &mut watch), Next::Off));
}

#[test]
fn what_nobody_can_show_shows_its_target() {
    let mut server = server("preview-target");
    for line in [
        "/brush sphere stone 2",
        "/brush command 2 say hi",
        "/brush butcher 5",
        "/brush copypaste",
        "/brush line stone",
        "/brush sphere stone 2",
    ] {
        server.type_line(line);
        let is_last = line.contains("sphere");
        server.type_line(if is_last {
            "/visualize 1"
        } else {
            "/visualize 2"
        });
        aims(&mut server, [2, 63, 2]);
        server = server.again();
        let seen = shown(&server, &mut Watch::default());
        assert_eq!(seen.err(), Some([2, 63, 2]), "{line}");
    }
    // Looking sets no point.
    let points = |session: &Session| session.bindings[STICK].points.at.len();
    server.type_line("/brush line stone");
    assert_eq!(server.state.sessions.get(server.sender).with(points), 0);
}

#[test]
fn the_command_and_the_wheel_go_through_the_modes() {
    let server = server("preview-modes");
    assert!(server.type_line("/visualize")[0].contains("no brush"));
    server.type_line("/brush sphere stone 2");
    let mode = || {
        let slot = server.state.sessions.get(server.sender);
        slot.with(|session| session.bindings[STICK].preview)
    };
    for (line, expected) in [
        ("/visualize", Preview::Target),
        ("/vis", Preview::Blocks),
        ("/br visualize", Preview::None),
        ("/visualize 2", Preview::Blocks),
    ] {
        server.type_line(line);
        assert_eq!(mode(), expected, "{line}");
    }
    server.type_line("/scroll visual");
    for (forward, expected) in [
        (true, Preview::None),
        (false, Preview::Blocks),
        (false, Preview::Target),
    ] {
        let hands = (server.held, server.off_hand);
        scroll(hands, forward, server.sender, &server.state, &server).unwrap();
        assert_eq!(mode(), expected);
    }
}
