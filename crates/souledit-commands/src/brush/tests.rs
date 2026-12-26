//! Binding brushes, their settings, and what a click asks for.

use souledit_core::common::pos::{BlockIndex, BlockPos};
use souledit_core::common::section::SectionContent;
use souledit_core::engine::Urgency;
use souledit_core::op::{Operation, Trouble};
use souledit_core::sim::{SimClock, SimWorld, states};
use souledit_core::trace::Sight;

use crate::limits::UNRESTRICTED;
use crate::testing::Server;
use crate::testing::world::{at, carry_out, empty, put};

const STICK: &str = "minecraft:stick";

/// A player with a stick who looks at stone.
fn server(name: &str) -> Server {
    let mut server = Server::new(name);
    server.held = Some(STICK);
    server.sight = Some(Sight {
        at: BlockPos::new(8, 40, 8),
        before: BlockPos::new(8, 40, 8).offset([0, 1, 0]),
        state: Some(states().parse("stone").unwrap()),
        is_hit: true,
    });
    server
}

/// How many blocks of a stone world the last click changes into `name`.
fn changed(server: &Server, name: &str) -> usize {
    let table = states();
    let state = |name| table.parse(name).unwrap();
    let mut world = SimWorld::new(-4..=19, state("stone"), SimClock::default());
    world.set_state(BlockPos::new(8, 41, 8), state("dirt"));
    let edits = server.edits.borrow();
    let edit = edits.last().unwrap();
    let bounds = edit.operation.bounds();
    let mut found = 0;
    for chunk in bounds.chunks() {
        let mut new: Vec<_> = bounds.section_heights().map(SectionContent::keep).collect();
        match &edit.operation {
            Operation::Block(operation) => {
                for section in &mut new {
                    operation.compute(chunk.section(section.y), &world, section);
                }
            }
            Operation::Column(operation) => operation.compute(chunk, &world, &mut new),
            Operation::Search(_) => unreachable!("no brush here searches"),
        }
        let is_there = |new: &SectionContent, at| new.blocks.get(at) == state(name);
        let count =
            |new: &SectionContent| BlockIndex::all().filter(|&at| is_there(new, at)).count();
        found += new.iter().map(count).sum::<usize>();
    }
    found
}

#[test]
fn a_click_makes_the_edit_that_was_bound() {
    let server = server("brush-click");
    assert_eq!(server.click(STICK), [""; 0]);
    for (line, blocks) in [
        ("/brush sphere dirt", 81),
        ("/br s dirt 1 -h", 6 + 12),
        ("/brush cyl dirt 0 3", 3),
        ("//br c dirt 1 -2", 2 * 9),
        ("/brush cylinder dirt 1 2 -h", 2 * 8),
    ] {
        let bound = server.type_line(line);
        assert!(bound[0].contains(STICK), "{bound:?}");
        assert!(server.edits.borrow().is_empty(), "nothing before a click");
        assert_eq!(server.click(STICK), [""; 0]);
        assert_eq!(changed(&server, "dirt"), blocks, "{line}");
        let edit = server.edits.borrow_mut().pop().unwrap();
        assert!(edit.is_quiet && edit.urgency == Urgency::Interactive);
        let command = edit.recording.unwrap().command;
        assert!(command.starts_with("/brush ") && command.contains("dirt"));
    }
    assert_eq!(server.click("minecraft:bone"), [""; 0]);
    assert!(server.edits.borrow().is_empty());
}

#[test]
fn settings_change_the_held_brush_only() {
    let mut server = server("brush-settings");
    assert!(server.type_line("/size 3")[0].contains("no brush"));
    server.type_line("/brush sphere dirt 1");
    for (line, block, blocks) in [
        ("/size 0", "dirt", 1),
        ("/br size 1", "dirt", 19),
        ("/mat sand", "sand", 19),
        ("/material \"50%sand, 50%sand\"", "sand", 19),
        ("/mask dirt", "sand", 1),
        ("/mask #id", "sand", 18),
        ("/br mask", "sand", 19),
    ] {
        let answer = server.type_line(line);
        assert_eq!(answer.len(), 1, "{answer:?}");
        server.click(STICK);
        assert_eq!(changed(&server, block), blocks, "{line}");
    }
    assert!(server.type_line("/mask stoone")[1].contains("stoone"));
    // `//size` is about the selection.
    assert!(server.type_line("//size")[0].contains("//wand"));
    assert!(server.type_line("//help //size")[0].starts_with("//size"));
    assert!(server.type_line("//help /size")[0].starts_with("/size <radius>"));

    server.held = Some("minecraft:bone");
    assert!(server.type_line("/mask dirt")[0].contains("no brush"));
    server.type_line("/brush smooth");
    assert!(server.type_line("/mat dirt")[0].contains("no pattern"));
    assert_eq!(server.type_line("/size 4").len(), 1);
    assert!(server.type_line("/brush none")[0].contains("no brush any more"));
    assert!(server.type_line("/none")[0].contains("Bind one"));
    let session = server.state.sessions.get(server.sender);
    assert!(session.with(|session| session.bindings.keys().eq([STICK])));
}

#[test]
fn a_brush_keeps_the_blocks_that_were_held_when_it_was_set() {
    let mut server = server("brush-held");
    server.items = vec![("weapon.offhand", "dirt"), ("hotbar.1", "sand")];
    server.type_line("/brush sphere offhand 1");
    server.items = vec![("weapon.offhand", "sand"), ("hotbar.1", "dirt")];
    for (line, block, blocks) in [
        ("/size 0", "dirt", 1),
        ("/size 1", "dirt", 19),
        // At one side of the stone lies dirt.
        ("/mask !slot2", "dirt", 18),
        ("/mask", "dirt", 19),
        ("/mat offhand", "sand", 19),
        ("/mask slot2", "sand", 1),
    ] {
        let answer = server.type_line(line);
        assert_eq!(answer.len(), 1, "{answer:?}");
        server = server.again();
        server.read.take();
        server.click(STICK);
        assert_eq!(changed(&server, block), blocks, "{line}");
        assert_eq!(server.read.take(), [""; 0], "a click reads nothing");
        server = server.again();
    }
    assert!(server.type_line("/mat slot3")[0].contains("slot 3"));

    // After a restart what is there at the click counts.
    let session = server.state.sessions.get(server.sender);
    session.change(|session| {
        let binding = session.bindings.get_mut(STICK).unwrap();
        (binding.captured, binding.mask_captured) = (None, None);
    });
    server.items = vec![("weapon.offhand", "dirt"), ("hotbar.1", "stone")];
    let server = server.again();
    server.read.take();
    server.click(STICK);
    assert_eq!(changed(&server, "dirt"), 18);
    assert_eq!(server.read.take(), ["hotbar.1", "weapon.offhand"]);
}

#[test]
fn a_brush_counts_from_the_clicked_block_and_remembers_what_it_has_changed() {
    let server = server("brush-origin");
    let click = |server: &Server, block, blocks| {
        assert_eq!(server.click(STICK), [""; 0]);
        assert_eq!(changed(server, block), blocks);
    };
    server.type_line("/brush sphere #relative[=y==1?3:-1] 1");
    // The five blocks above the middle one.
    click(&server, "dirt", 5);
    server.type_line("/brush sphere #buffer[sand] 1");
    server.type_line("/mask \"!{[0][0] !#yaxis\"");
    click(&server, "sand", 16);
    click(&server, "sand", 0);
    // What the mask keeps out was the brush's turn too.
    server.type_line("/mask");
    click(&server, "sand", 0);
    server.type_line("/mat #buffer[sand]");
    click(&server, "sand", 19);
}

#[test]
fn the_view_ends_as_set() {
    let mut server = server("brush-view");
    server.type_line("/brush sphere dirt 0");
    server.click(STICK);
    assert_eq!(server.looked.take().unwrap().0, 300);
    assert_eq!(server.type_line("/range 301").len(), 1);
    server.type_line("/tracemask >air");
    server.sight = server.sight.map(|sight| Sight {
        is_hit: false,
        ..sight
    });
    server.edits.borrow_mut().clear();
    assert!(server.click(STICK)[0].contains("300"));
    let (range, reach) = server.looked.take().unwrap();
    assert_eq!((range, reach.blocks), (300, 1));
    assert!(server.edits.borrow().is_empty());
    // With a range of their own, players build in the air.
    server.type_line("/range 20");
    assert_eq!(server.click(STICK), [""; 0]);
    assert_eq!(server.looked.take().unwrap().0, 20);
    assert_eq!(server.edits.borrow().len(), 1);
}

#[test]
fn what_is_not_allowed_is_told_when_binding_and_at_every_click() {
    let mut server = server("brush-limits");
    server.denied.push(UNRESTRICTED);
    assert!(server.type_line("/brush sphere dirt 7")[0].contains('6'));
    assert!(server.type_line("/brush cyl dirt 2 7")[0].contains('6'));
    assert!(server.type_line("/brush smooth 2 21")[0].contains("20"));
    assert!(server.type_line("/brush cyl dirt 2 0")[0].contains("height"));
    let fault = server.type_line("/brush sphere dirrt 2");
    assert_eq!(fault[1], "/brush sphere dirrt ← here 2");
    server.type_line("/brush sphere dirt 6");
    assert!(server.type_line("/size 6.5")[0].contains('6'));
    server.configure("limits.default.max-brush-radius = 5");
    assert!(server.click(STICK)[0].contains('5'));
    // The size a brush has by itself is never too large.
    server.configure("limits.default.max-brush-radius = 1");
    server.type_line("/brush sphere dirt");
    assert_eq!(server.click(STICK), [""; 0]);
    assert_eq!(server.edits.borrow().len(), 1);

    server.waiting = 10;
    assert_eq!(server.click(STICK), [""; 0]);
    server.waiting = 0;
    server.denied.push("souledit.brush.sphere");
    assert!(server.click(STICK)[0].contains("no longer"));
    assert_eq!(server.edits.borrow().len(), 1);
}

#[test]
fn not_every_item_can_be_a_brush() {
    let mut server = server("brush-items");
    let bind = |server: &Server| server.type_line("/brush sphere dirt").remove(0);
    server.held = None;
    assert!(bind(&server).contains("main hand"));
    server.held = Some("minecraft:wooden_axe");
    assert!(bind(&server).contains("wand"));
    server.held = Some("minecraft:stone");
    assert!(bind(&server).contains("Right click"));
    server.configure("brush.allow-blocks = false");
    assert!(bind(&server).contains("no block"));
}

#[test]
fn the_size_of_a_brush_comes_from_the_settings_also_when_it_is_bound() {
    let server = server("brush-defaults");
    server.type_line("/brush sphere dirt");
    server.configure("defaults.brush-sphere-radius = 1");
    let mut server = server.again();
    server.click(STICK);
    assert_eq!(changed(&server, "dirt"), 19);

    server.denied.push(UNRESTRICTED);
    let usage =
        |server: &Server, name: &str| server.type_line(&format!("//help brush {name}"))[0].clone();
    assert!(usage(&server, "sphere").contains("[radius=1]"));
    server.configure("defaults = { brush-sphere-radius = 9, brush-cylinder-height = -9 }");
    let server = server.again();
    assert!(usage(&server, "sphere").contains("[radius=6]"));
    assert!(usage(&server, "cylinder").contains("[height=-6]"));
    // A brush may always have the size it was delivered with.
    server.configure("limits.default.max-brush-radius = 3");
    let server = server.again();
    assert!(usage(&server, "set").contains("[radius=5]"));
    assert!(usage(&server, "smooth").contains("[radius=2] [iterations=4]"));
}

#[test]
fn the_feature_brush_places_features_on_the_ground() {
    let mut server = server("brush-feature");
    let mut world = empty();
    for x in 0..16 {
        for z in 0..16 {
            put(&mut world, [x, 40, z], "stone");
        }
    }
    let told = server.type_line("/brush feature cuboid 1 100 igloo");
    assert!(told[0].contains("no feature"), "{told:?}");
    server.type_line("/brush feature cuboid 1 100 geode");
    server.click(STICK);
    let edit = server.edits.borrow_mut().pop().unwrap();
    assert!(edit.is_quiet && edit.recording.is_some());
    assert_eq!(carry_out(edit, &mut world), [""; 0]);
    assert_eq!(
        [[7, 41, 7], [9, 41, 9], [10, 41, 9]].map(|place| at(&world, place)),
        ["red_wool", "red_wool", "air"]
    );
    server.trouble = Some(Trouble::Missing);
    server.click(STICK);
    let edit = server.edits.borrow_mut().pop().unwrap();
    assert!(carry_out(edit, &mut world)[0].contains("newer Soulshale"));
}
