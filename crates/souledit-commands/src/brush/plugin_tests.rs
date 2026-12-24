//! Brushes of other plugins, whose answers the test makes up.

use std::sync::Arc;

use souledit_core::common::pos::BlockPos;
use souledit_core::foreign::{Ask, Filled, Kind, NoAnswer, Offer, Offers, Request, Wrong};
use soulkit::selection::Area;

use super::preview_tests::aims;
use super::terrain_tests::{STICK, count, plain, server};
use super::{Drawn, Reply};
use crate::foreign::Step;
use crate::preview::{Next, Watch};
use crate::testing::Server;
use crate::testing::world::carry_out;

const WORLD: &str = "minecraft:overworld";

/// A plugin whose brushes take the word `high` at most.
#[derive(Debug)]
struct Picky;

impl Ask for Picky {
    fn check(&self, _: Kind, _: &str, arguments: &[String]) -> Result<(), NoAnswer> {
        if arguments.iter().all(|text| text == "high") {
            return Ok(());
        }
        Err(NoAnswer::Said("Only high.".to_owned()))
    }

    fn fill(&self, _: &Request<'_>) -> Result<Filled, NoAnswer> {
        Err(NoAnswer::Busy)
    }

    fn matching(&self, _: &Request<'_>) -> Result<Vec<u8>, NoAnswer> {
        Err(NoAnswer::Busy)
    }
}

/// Adds the brushes `dome` with a pattern and `sphere` without one.
fn add(server: &Server, plugin: &str) {
    let offer = |name: &str, takes_pattern, size| Offer {
        name: name.to_owned(),
        usage: "[high]".to_owned(),
        help: "A brush.".to_owned(),
        takes_pattern,
        size,
    };
    let offers = Offers {
        brushes: vec![offer("dome", true, 1.0), offer("sphere", false, 40.0)],
        ..Offers::default()
    };
    let ask: Arc<dyn Ask> = Arc::new(Picky);
    let refused = server
        .state
        .change_others(|names| names.add(plugin, &ask, offers));
    assert_eq!(refused, []);
}

/// A cube around the place of the click.
fn cube(at: BlockPos, size: f64, pattern: Option<&str>) -> Drawn {
    let by = super::whole(size).cast_signed();
    let corners = [at.offset([-by; 3]), at.offset([by; 3])];
    Drawn {
        step: Step::Set {
            world: WORLD.to_owned(),
            area: Area::Cuboid(corners),
            pattern: pattern.unwrap_or("stone").to_owned(),
            mask: None,
            clipboard: None,
        },
        clipboard: None,
    }
}

/// Answers the last question with a cube.
fn answer(server: &Server) -> Vec<String> {
    let question = server.asked.borrow_mut().pop().unwrap();
    let used = question.used;
    let drawn = cube(used.at, used.size, used.pattern.as_deref());
    server.lines((question.then)(server, Ok(Some(drawn))))
}

#[test]
fn a_brush_of_a_plugin_is_set_like_ours() {
    let mut server = server("plugin-brush");
    aims(&mut server, [0, 63, 0]);
    add(&server, "arena");
    let mut server = server.again();
    server.denied.push(crate::limits::UNRESTRICTED);
    let bound = server.type_line("/brush dome sand");
    assert!(bound[0].contains("arena:dome"), "{bound:?}");
    for (line, block, blocks) in [
        ("/size 1", "sand", 27),
        ("/size 0", "sand", 1),
        ("/size 2", "sand", 125),
        ("/mat stone", "stone", 125),
        ("/mask dirt", "stone", 75),
        ("/smask sand", "stone", 0),
    ] {
        assert_eq!(server.type_line(line).len(), 1);
        assert_eq!(server.click(STICK), [""; 0]);
        // The next one waits until the plugin has answered.
        assert!(server.click(STICK)[0].contains("arena is busy"));
        assert_eq!(answer(&server), [""; 0]);
        let edit = server.edits.borrow_mut().pop().unwrap();
        let command = edit.recording.as_ref().unwrap().command.clone();
        assert!(command.starts_with("/brush arena:dome "), "{command}");
        let mut world = plain();
        carry_out(edit, &mut world);
        let before = count(&plain(), block);
        assert_eq!(count(&world, block) - before, blocks, "{line}");
    }

    // Ours has the name, and size 40 is that of the brush itself.
    server.type_line("/brush sphere dirt");
    server.click(STICK);
    assert!(server.asked.borrow().is_empty());
    server.edits.take();
    server.configure("limits.default.max-brush-radius = 3");
    server.type_line("/primary arena:sphere high");
    server.click(STICK);
    assert_eq!(server.asked.borrow()[0].used.size, 40.0);
    assert_eq!(server.asked.borrow()[0].used.arguments, ["high"]);
    answer(&server);
    assert!(server.type_line("/size 41")[0].contains("40"));
    let list = server.type_line("/brush").join("\n");
    assert!(
        list.contains("/brush arena:sphere [radius=40] [high]"),
        "{list}"
    );
    assert!(list.contains("/brush dome <pattern>"), "{list}");
    let wrong = server.type_line("/brush dome sand 1 low").join(" ");
    assert!(
        wrong.contains("The plugin arena says: Only high."),
        "{wrong}"
    );
    let wrong = server.type_line("/brush dome sannd").join(" ");
    assert!(wrong.contains("/brush dome sannd ← here"), "{wrong}");
}

#[test]
fn a_wrong_answer_or_a_plugin_that_is_gone_is_told() {
    let mut server = server("plugin-brush-gone");
    aims(&mut server, [0, 63, 0]);
    add(&server, "arena");
    server = server.again();
    server.type_line("/brush dome sand");
    let elsewhere = || {
        let mut drawn = cube(BlockPos::new(0, 0, 0), 1.0, None);
        if let Step::Set { world, .. } = &mut drawn.step {
            "minecraft:the_end".clone_into(world);
        }
        drawn
    };
    for (reply, text) in [
        (Ok(Some(elsewhere())), "wrong answer"),
        (
            Ok(Some(cube(
                BlockPos::new(0, 0, 0),
                1.0,
                Some("nothing_known"),
            ))),
            "nothing_known",
        ),
        (Err(Wrong::Said("Not here.".to_owned())), "Not here."),
        (Ok(None), ""),
    ] {
        server.click(STICK);
        let question = server.asked.borrow_mut().pop().unwrap();
        let told = server.lines((question.then)(&server, reply)).join(" ");
        assert!(told.contains(text), "{told}");
        assert_eq!(told.is_empty(), text.is_empty());
        assert!(server.edits.borrow().is_empty());
    }
    server.state.change_others(|names| names.remove("arena"));
    server = server.again();
    let gone = "The plugin arena is not there any more.";
    assert_eq!(server.click(STICK), [gone]);
    assert!(
        server
            .type_line("/brush dome sand")
            .join(" ")
            .contains(gone)
    );
    add(&server, "arena");
    assert_eq!(server.again().click(STICK), [""; 0]);
}

#[test]
fn a_plugin_is_asked_once_for_what_the_player_sees() {
    let mut server = server("plugin-brush-preview");
    aims(&mut server, [0, 63, 0]);
    add(&server, "arena");
    server = server.again();
    server.type_line("/brush dome sand");
    server.type_line("/visualize 2");
    let mut watch = Watch::default();
    let Next::Ask(question, _) = watch.look(server.sender, &server.state, 0, &server) else {
        panic!("no question");
    };
    let next = watch.look(server.sender, &server.state, 0, &server);
    assert!(matches!(next, Next::Same), "{next:?}");
    let used = question.used.clone();
    let reply: Reply = Ok(Some(cube(used.at, used.size, Some("50%sand,50%stone"))));
    let seen = (question.then)(&server, reply.clone()).unwrap();
    server = server.again();
    server.click(STICK);
    let question = server.asked.borrow_mut().pop().unwrap();
    assert_eq!(question.used, used, "the click asks the same");
    server.lines((question.then)(&server, reply));
    let clicked = server.edits.borrow_mut().pop().unwrap();
    let after = |edit| {
        let mut world = plain();
        carry_out(edit, &mut world);
        count(&world, "sand")
    };
    assert_eq!(after(seen), after(clicked));
}
