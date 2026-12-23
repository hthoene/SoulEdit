//! The commands and the brush of the clipboard, with their edits carried out in a simulated world.

use std::sync::Arc;

use souledit_core::common::nbt::{Compound, EncodedCompound, Tag};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::section::{BlockEntity, SectionContent};
use souledit_core::common::shape::Selection;
use souledit_core::engine::{End, Summary};
use souledit_core::op::{Operation, SearchStep};
use souledit_core::pattern;
use souledit_core::sim::{SimClock, SimWorld, states};
use souledit_core::trace::Sight;
use souledit_core::world::{OldWorld, WorldAccess};

use crate::NewEdit;
use crate::limits::UNRESTRICTED;
use crate::session::Sender;
use crate::testing::{Server, english, tables};

const WORLD: &str = "minecraft:overworld";

fn block(at: [i32; 3]) -> BlockPos {
    BlockPos::new(at[0], at[1], at[2])
}

fn select(server: &Server, min: [i32; 3], max: [i32; 3]) {
    let session = server.state.sessions.get(server.sender);
    let area = BlockBox::new(block(min), block(max));
    session.change(|s| *s.selections.of(WORLD) = Selection::Cuboid(area.into()));
}

fn empty() -> SimWorld {
    let air = states().parse("air").unwrap();
    SimWorld::new(-4..=19, air, SimClock::default())
}

fn put(world: &mut SimWorld, at: [i32; 3], state: &str) {
    world.set_state(block(at), states().parse(state).unwrap());
}

fn at(world: &SimWorld, at: [i32; 3]) -> String {
    states()
        .text(world.state(block(at)).unwrap())
        .to_string()
        .replace("minecraft:", "")
}

/// Carries an edit out and answers what is told then.
fn carry_out(edit: NewEdit, world: &mut SimWorld) -> Vec<String> {
    let mut operation = edit.operation;
    let mut changed = 0;
    loop {
        match operation {
            Operation::Search(mut search) => {
                let mut chunks = Vec::new();
                operation = loop {
                    match search.step(&chunks, world) {
                        SearchStep::Read(next) => chunks = next,
                        SearchStep::Go(next) => break next,
                        SearchStep::Done => return tell(edit.tell, End::Done, 0),
                    }
                };
            }
            Operation::Block(block) => {
                let old = world.clone();
                for chunk in block.bounds().chunks() {
                    for y in block.bounds().section_heights() {
                        let mut new = [SectionContent::keep(y)];
                        block.compute(chunk.section(y), &old, &mut new[0]);
                        changed += world.write(chunk, &new).unwrap();
                    }
                }
                return tell(edit.tell, End::Done, changed.into());
            }
            Operation::Column(_) => unreachable!(),
        }
    }
}

fn tell(tell: Option<crate::Tell>, end: End, changed: u64) -> Vec<String> {
    let summary = Summary {
        end,
        changed,
        entities: 0,
        left_out: 0,
        not_loaded: 0,
        took_ns: 1,
    };
    let lines = tell.unwrap().about(&summary);
    lines.iter().map(english).collect()
}

/// Types a line, carries out its edit and answers what is told in the end.
fn run(server: &Server, world: &mut SimWorld, line: &str) -> Vec<String> {
    let told = server.type_line(line);
    let edit = server.edits.borrow_mut().pop();
    edit.map_or(told, |edit| carry_out(edit, world))
}

#[test]
fn a_copy_is_pasted_turned_and_mirrored_from_where_the_player_stands() {
    let server = Server::new("copy");
    let mut world = empty();
    // The player stands at 10, 64, -5 and looks south.
    put(&mut world, [12, 64, -5], "oak_stairs[facing=east]");
    put(&mut world, [12, 65, -5], "chest[facing=north]");
    let data = Compound::from_iter([(Box::from("Items"), Tag::Int(7))]);
    let chest = BlockEntity {
        block: block([12, 65, -5]).index(),
        data: EncodedCompound::new(&data).unwrap(),
    };
    world.set_block_entity(block([12, 65, -5]), chest);
    select(&server, [12, 64, -5], [12, 66, -5]);
    assert_eq!(
        run(&server, &mut world, "//copy"),
        ["3 blocks are in your clipboard."]
    );
    assert_eq!(
        server.type_line("//size -c"),
        [
            "Size: 1 × 3 × 1",
            "Origin, counted from the lowest corner: -2, 0, 0",
            "Blocks: 3",
            "Chests, signs and other blocks with data: 1",
        ]
    );
    put(&mut world, [8, 66, -5], "stone");
    server.type_line("//rotate 180");
    let told = run(&server, &mut world, "//paste -as");
    assert!(told[0].starts_with("2 blocks changed"), "{told:?}");
    assert!(told[1].contains("8, 64, -5 to 8, 66, -5"), "{told:?}");
    assert!(at(&world, [8, 64, -5]).contains("facing=west"));
    assert!(at(&world, [8, 65, -5]).contains("facing=south"));
    assert_eq!(at(&world, [8, 66, -5]), "stone");
    let section = world.section(block([8, 65, -5]).section()).unwrap();
    assert_eq!(section.block_entities.len(), 2);

    // Two quarters more and a mirror away from the player change nothing along x.
    server.type_line("//rotate -90");
    server.type_line("//rotate 270");
    server.type_line("//flip");
    put(&mut world, [12, 64, -5], "air");
    run(&server, &mut world, "//paste -o");
    assert!(at(&world, [12, 64, -5]).contains("facing=east"));
    assert!(at(&world, [12, 65, -5]).contains("facing=south"));

    server.type_line("/placement world 5 up");
    run(&server, &mut world, "//paste -m chest");
    assert!(at(&world, [2, 6, 0]).contains("chest"));
    assert_eq!(at(&world, [2, 5, 0]), "air");
}

#[test]
fn a_cut_leaves_air_or_a_pattern() {
    let server = Server::new("cut");
    let mut world = empty();
    for x in 0..4 {
        put(&mut world, [x, 0, 0], if x == 1 { "dirt" } else { "stone" });
    }
    select(&server, [0, 0, 0], [3, 0, 0]);
    let told = run(&server, &mut world, "//cut sand -e -m stone");
    assert_eq!(told[0], "4 blocks are in your clipboard.");
    assert!(told[1].starts_with("3 blocks changed"), "{told:?}");
    assert_eq!(told[2], "-e has no effect yet.");
    let row = |world: &SimWorld| [0, 1, 2, 3].map(|x| at(world, [x, 0, 0]));
    assert_eq!(row(&world), ["sand", "dirt", "sand", "sand"]);
    run(&server, &mut world, "//paste -o");
    assert_eq!(row(&world), ["stone", "air", "stone", "stone"]);
    run(&server, &mut world, "//cut");
    assert_eq!(row(&world), ["air"; 4]);
}

#[test]
fn patterns_can_name_the_clipboard() {
    let server = Server::new("clipboard-pattern");
    let mut world = empty();
    select(&server, [0, 0, 0], [1, 0, 0]);
    let slot = server.state.sessions.get(server.sender);
    let is_known = || {
        let context = slot.with(|session| session.context(&tables(), WORLD, 1));
        pattern::parse("#clipboard", &context).is_ok()
    };
    assert!(!is_known());
    run(&server, &mut world, "//copy");
    assert!(is_known());
}

#[test]
fn commands_typed_during_a_copy_mean_the_new_clipboard() {
    let server = Server::new("during-copy");
    let mut world = empty();
    put(&mut world, [0, 0, 0], "stone");
    select(&server, [0, 0, 0], [0, 0, 0]);
    for line in ["//copy", "//rotate 90", "//paste"] {
        server.type_line(line);
    }
    assert!(server.type_line("//size -c")[2].contains("still"));
    for edit in server.edits.take() {
        carry_out(edit, &mut world);
    }
    // Ten blocks west and five south of the player: after the turn ten north and five west.
    assert_eq!(at(&world, [5, 0, -15]), "stone");
}

#[test]
fn a_copy_that_does_not_end_leaves_the_old_clipboard() {
    let server = Server::new("copy-cancelled");
    let mut world = empty();
    select(&server, [0, 0, 0], [1, 0, 0]);
    run(&server, &mut world, "//copy");
    select(&server, [0, 0, 0], [8, 0, 0]);
    server.type_line("//copy");
    server.type_line("//paste");
    let mut edits = server.edits.take().into_iter();
    let copy = edits.next().unwrap();
    assert!(server.type_line("//size -c")[0].contains("9 × 1 × 1"));
    assert_eq!(tell(copy.tell, End::Cancelled, 0).len(), 1);
    let told = carry_out(edits.next().unwrap(), &mut world);
    assert!(told[0].starts_with("Nothing was pasted"), "{told:?}");
    assert!(server.type_line("//size -c")[0].contains("2 × 1 × 1"));
    // One that is dropped without a word as well.
    server.type_line("//copy");
    server.edits.take();
    assert!(server.type_line("//size -c")[0].contains("2 × 1 × 1"));
}

#[test]
fn limits_hold_for_the_clipboard() {
    let mut server = Server::new("clipboard-limits");
    let mut world = empty();
    let row = "limits.default.max-clipboard = 100\nlimits.default.max-block-entities = 1";
    server.configure(row);
    server.denied.push(UNRESTRICTED);
    select(&server, [0, 0, 0], [100, 0, 0]);
    assert!(server.type_line("//copy")[0].contains("at most 100"));
    for x in 0..2 {
        put(&mut world, [x, 0, 0], "chest");
        let data = EncodedCompound::new(&Compound::new()).unwrap();
        let index = block([x, 0, 0]).index();
        world.set_block_entity(block([x, 0, 0]), BlockEntity { block: index, data });
    }
    select(&server, [0, 0, 0], [1, 0, 0]);
    let told = run(&server, &mut world, "//cut");
    assert!(told[0].contains("more than 1 chests"), "{told:?}");
    assert_eq!(told.len(), 1);
    assert!(at(&world, [0, 0, 0]).starts_with("chest"));
    assert!(server.type_line("//paste")[0].contains("//copy"));
}

#[test]
fn what_cannot_be_done_is_explained() {
    let mut server = Server::new("clipboard-errors");
    let mut world = empty();
    for line in [
        "//paste",
        "//rotate 90",
        "//flip",
        "/clearclipboard",
        "//size -c",
    ] {
        assert!(server.type_line(line)[0].contains("//copy"), "{line}");
    }
    select(&server, [0, 0, 0], [1, 0, 0]);
    run(&server, &mut world, "//copy");
    assert!(server.type_line("//rotate 45")[0].contains("90"));
    assert!(server.type_line("//flip ne")[1].contains("ne"));
    assert_eq!(server.type_line("//paste -n").len(), 1);
    assert!(server.edits.borrow().is_empty());
    server.type_line("/clearclipboard");
    assert!(server.type_line("//paste")[0].contains("//copy"));

    server.sender = Sender::Console;
    server.state.start(std::time::SystemTime::now()).unwrap();
    server.type_line("//world overworld");
    select(&server, [3, 0, 0], [4, 0, 0]);
    run(&server, &mut world, "//copy");
    assert!(server.type_line("//paste")[0].contains("/placement"));
    server.type_line("/placement world");
    let edit = server.type_line("//paste");
    assert_eq!(edit, [""; 0]);
    let edit = server.edits.take().remove(0);
    // From its lowest corner on.
    assert_eq!(edit.operation.bounds().min(), block([0, 0, 0]));
}

#[test]
fn a_player_who_comes_back_finds_the_clipboard_unless_its_memory_is_needed() {
    let server = Server::new("absent");
    let mut world = empty();
    select(&server, [0, 0, 0], [1, 0, 0]);
    run(&server, &mut world, "//copy");
    let sessions = &server.state.sessions;
    let leave = || {
        sessions.quit(server.sender);
        let now = std::time::SystemTime::now();
        sessions.leave(server.sender, now).unwrap();
        sessions.count()
    };
    assert_eq!(leave(), 1);
    let slot = sessions.join(server.sender);
    assert!(slot.is_ready() && slot.with(|s| s.clipboard().is_some()));
    leave();
    let used = Arc::clone(&server.state.clipboards);
    drop(slot);
    sessions.drop_absent_clipboards();
    assert_eq!((sessions.count(), used.used()), (0, 0));
}

#[test]
fn the_brush_pastes_what_was_copied_when_it_was_bound() {
    const STICK: &str = "minecraft:stick";
    let mut server = Server::new("clipboard-brush");
    server.held = Some(STICK);
    server.sight = Some(Sight {
        at: block([100, 40, 100]),
        state: states().parse("stone").ok(),
        is_hit: true,
    });
    let mut world = empty();
    put(&mut world, [0, 0, 0], "stone");
    put(&mut world, [2, 0, 0], "dirt");
    assert!(server.type_line("/brush clipboard")[0].contains("//copy"));
    select(&server, [0, 0, 0], [2, 1, 2]);
    run(&server, &mut world, "//copy");
    assert!(server.type_line("/brush clipboard -e")[0].contains("-e"));
    assert!(server.type_line("/brush clipboard -a")[0].contains(STICK));
    server.type_line("/clearclipboard");
    let click = |server: &Server, world: &mut SimWorld| {
        assert_eq!(server.click(STICK), [""; 0]);
        let mut edit = server.edits.borrow_mut().pop().unwrap();
        assert!(edit.is_quiet);
        edit.tell = Some(crate::Tell::new(|_| Vec::new()));
        carry_out(edit, world);
    };
    put(&mut world, [101, 42, 101], "sand");
    click(&server, &mut world);
    assert_eq!(at(&world, [99, 41, 99]), "stone");
    assert_eq!(at(&world, [101, 41, 99]), "dirt");
    assert_eq!(at(&world, [101, 42, 101]), "sand", "air is left out");

    // Every quarter turn comes up within a few clicks.
    select(&server, [0, 0, 0], [2, 0, 2]);
    run(&server, &mut world, "//copy");
    server.type_line("/br copy -r");
    server.sight.as_mut().unwrap().at = block([200, 40, 100]);
    click(&server, &mut world);
    let corners = [[199, 41, 99], [201, 41, 99], [201, 41, 101], [199, 41, 101]];
    assert!(corners.iter().any(|&corner| at(&world, corner) == "stone"));

    // Its size is limited like that of others.
    server.denied.push(UNRESTRICTED);
    select(&server, [0, 0, 0], [13, 0, 0]);
    run(&server, &mut world, "//copy");
    assert!(server.type_line("/brush clipboard")[0].contains('6'));
}
