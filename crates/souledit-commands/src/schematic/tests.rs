//! The commands for schematics, with files in a folder of the test.

mod several;

use std::fs;
use std::io::Write as _;
use std::path::PathBuf;

use flate2::Compression;
use flate2::write::GzEncoder;
use souledit_core::common::nbt::{Compound, EncodedCompound, Tag, write_named};
use souledit_core::common::section::BlockEntity;
use souledit_core::sim::SimWorld;
use souledit_core::world::OldWorld as _;
use soulkit::command::run::suggest;

use super::{CHANGE_OTHERS, SEE_OTHERS};
use crate::COMMANDS;
use crate::Outcome;
use crate::limits::UNRESTRICTED;
use crate::session::Sender;
use crate::testing::world::{at, block, empty, entity, put, run, select};
use crate::testing::{Server, english};

const OTHER: Sender = Sender::Player(2);
const OTHERS_FOLDER: &str = "00000000-0000-0000-0000-000000000002";

/// A player who may do what players may, and a small building in their clipboard.
fn server(name: &str) -> (Server, SimWorld) {
    let mut server = Server::new(name);
    server.denied = vec![UNRESTRICTED, CHANGE_OTHERS, SEE_OTHERS];
    server.state.start(std::time::SystemTime::now()).unwrap();
    let mut world = empty();
    put(&mut world, [12, 64, -5], "oak_stairs[facing=east]");
    put(&mut world, [12, 65, -5], "chest[facing=north]");
    let data = Compound::from_iter([(Box::from("Items"), Tag::Int(7))]);
    let chest = BlockEntity {
        block: block([12, 65, -5]).index(),
        data: EncodedCompound::new(&data).unwrap(),
    };
    world.set_block_entity(block([12, 65, -5]), chest);
    select(&server, [12, 64, -5], [12, 66, -5]);
    run(&server, &mut world, "//copy");
    (server, world)
}

/// Gives another player a clipboard too and lets them act.
fn as_other(server: &mut Server, act: impl FnOnce(&mut Server)) {
    let held = {
        let session = server.state.sessions.get(server.sender);
        session.with(|session| session.clipboard().cloned())
    };
    let me = std::mem::replace(&mut server.sender, OTHER);
    let slot = server.state.sessions.join(OTHER);
    let now = std::time::SystemTime::now();
    server.state.load_session(&slot, now).unwrap();
    slot.change(|session| session.set_clipboard(held));
    act(server);
    server.sender = me;
}

fn file(server: &Server, name: &str) -> PathBuf {
    server
        .state
        .shelf(server.sender, |_| true)
        .folder
        .join(name)
}

/// What a line is answered with, as one text.
fn told(server: &Server, line: &str) -> String {
    server.type_line(line).join("\n")
}

#[test]
fn a_building_goes_into_a_file_and_back() {
    let (server, mut world) = server("schem-back");
    server.type_line("//rotate 180");
    for format in ["", "sponge.2", "structure"] {
        let line = format!("/schem save houses/a {format} -f");
        let saved = told(&server, &line);
        assert!(saved.contains("houses/a."), "{saved}");
        assert!(saved.contains("3 blocks"), "{saved}");
        server.type_line("/clearclipboard");
        // A name that is given twice means the format.
        let name = if format == "structure" {
            "a.nbt"
        } else {
            "a.schem"
        };
        let loaded = told(&server, &format!("/schem load houses/{name}"));
        assert!(loaded.contains("3 blocks"), "{loaded}");
        run(&server, &mut world, "//paste");
        // A structure has no origin, so its lowest corner is where the player stands.
        let to = if format == "structure" {
            [10, 64, -5]
        } else {
            [8, 64, -5]
        };
        assert!(at(&world, to).contains("facing=west"), "{format}");
        let chest = block([to[0], 65, -5]);
        assert!(at(&world, [to[0], 65, -5]).contains("facing=south"));
        let section = world.section(chest.section()).unwrap();
        let has_data = |entity: &BlockEntity| entity.block == chest.index();
        assert!(section.block_entities.iter().any(has_data), "{format}");
        put(&mut world, to, "air");
    }
    let left: Vec<_> = fs::read_dir(file(&server, "houses")).unwrap().collect();
    assert_eq!(left.len(), 2, "{left:?}");
}

#[test]
fn entities_go_into_files_that_have_room_for_them() {
    let (mut server, mut world) = server("schem-entities");
    world
        .all_entities()
        .extend([1, 2].map(|id| entity(id, "pig", [12.5, 66.0, -4.5])));
    run(&server, &mut world, "//copy -e");
    for format in ["sponge.3", "sponge.2", "structure"] {
        told(&server, &format!("/schem save {format} {format}"));
        server.type_line("/clearclipboard");
        let loaded = told(&server, &format!("/schem load {format} {format}"));
        assert!(loaded.contains("2 entities"), "{loaded}");
    }
    server.configure("limits.default.max-entities = 1");
    let loaded = told(&server, "/schem load structure structure");
    assert!(loaded.contains("limit is 1"), "{loaded}");
    server.denied.clear();
    let loaded = told(&server, "/schem load structure structure");
    assert!(loaded.contains("It has 2 entities"), "{loaded}");
}

#[test]
fn a_copy_that_waits_is_saved_after_it() {
    let (server, mut world) = server("schem-waits");
    server.type_line("//copy");
    let edit = server.edits.borrow_mut().pop().unwrap();
    let told_first = told(&server, "/schem save a");
    assert!(server.waited.get(), "{told_first}");
    // The test does not wait; on a server the copy is over by then.
    assert!(
        told_first.contains("did not come to its end"),
        "{told_first}"
    );
    crate::testing::world::carry_out(edit, &mut world);
    assert!(told(&server, "/schem save a").contains("a.schem is saved"));
    assert!(!server.waited.get());
}

#[test]
fn a_file_is_only_replaced_on_demand_and_by_its_owner() {
    let (mut server, _) = server("schem-owner");
    assert!(told(&server, "/schem save a").contains("is saved"));
    assert!(told(&server, "/schem save a").contains("-f"));
    assert!(told(&server, "/schem save a -f").contains("is saved"));
    as_other(&mut server, |server| {
        for line in ["/schem save a", "/schem save a -f", "/schem delete a"] {
            assert!(told(server, line).contains("somebody else"), "{line}");
        }
        assert!(told(server, "/schem load a").contains("3 blocks"));
        assert!(told(server, "/schem move b").contains("somebody else"));
        server.denied.retain(|node| *node != CHANGE_OTHERS);
        assert!(told(server, "/schem save a -f").contains("is saved"));
        server.denied.push(CHANGE_OTHERS);
        assert!(told(server, "/schem save a -f").contains("is saved"));
    });
    assert!(told(&server, "/schem delete a").contains("somebody else"));

    // What an admin has put there belongs to nobody.
    fs::copy(file(&server, "a.schem"), file(&server, "b.schem")).unwrap();
    assert!(told(&server, "/schem delete b").contains("somebody else"));
    // A damaged list of owners is kept aside, and saving goes on.
    fs::write(file(&server, "owners.json"), "{").unwrap();
    assert!(told(&server, "/schem save c").contains("is saved"));
    assert!(file(&server, "owners.json.damaged").exists());
    assert_eq!(told(&server, "/schem delete c"), "c.schem is deleted.");
    assert!(!file(&server, "c.schem").exists());
    assert!(told(&server, "/schem delete c").contains("There is no schematic c"));
}

#[test]
fn a_loaded_file_moves_to_another_folder() {
    let (server, _) = server("schem-move");
    server.type_line("/schem save a");
    assert!(told(&server, "/schem move old").contains("does not come from a file"));
    server.type_line("/schem load a");
    server.type_line("//rotate 90");
    assert_eq!(
        told(&server, "/schem move old/ones"),
        "The file is now old/ones/a.schem."
    );
    assert!(file(&server, "old/ones/a.schem").exists() && !file(&server, "a.schem").exists());
    server.type_line("/schem save a");
    assert!(told(&server, "/schem move .").contains("already a file a.schem"));
    // It is still theirs.
    assert!(told(&server, "/schem save old/ones/a -f").contains("is saved"));
    server.type_line("/schem load a");
    fs::remove_file(file(&server, "a.schem")).unwrap();
    assert!(told(&server, "/schem move old").contains("There is no schematic a.schem"));
}

#[test]
fn everybody_can_have_a_folder_of_their_own() {
    let (mut server, _) = server("schem-own");
    server.configure("[schematics]\nper-player = true\nfolder = \"files/all\"");
    server.type_line("/schem save a");
    let own = file(&server, "00000000-0000-0000-0000-000000000001/a.schem");
    assert!(own.exists() && own.to_string_lossy().contains("files/all"));
    as_other(&mut server, |server| {
        assert!(told(server, "/schem load a").contains("There is no schematic"));
        let theirs = "00000000-0000-0000-0000-000000000001/a";
        for command in ["load", "delete", "save", "list"] {
            let line = format!("/schem {command} {theirs}");
            assert!(told(server, &line).contains("folders of others"), "{line}");
        }
        assert_eq!(server.type_line("/schem list").len(), 2);
        server.denied = vec![UNRESTRICTED, CHANGE_OTHERS];
        assert!(told(server, &format!("/schem load {theirs}")).contains("3 blocks"));
        assert!(told(server, &format!("/schem delete {theirs}")).contains("somebody else"));
        assert!(told(server, "/schem save b").contains("is saved"));
        assert!(told(server, &format!("/schem load {OTHERS_FOLDER}/b")).contains("3 blocks"));
    });
}

#[test]
fn a_player_can_only_keep_so_much() {
    let (server, _) = server("schem-limits");
    server.configure("limits.default.max-schematics = 2");
    for name in ["a", "b"] {
        assert!(told(&server, &format!("/schem save {name}")).contains("is saved"));
    }
    assert!(told(&server, "/schem save c").contains("at most 2"));
    assert!(told(&server, "/schem save b -f").contains("is saved"));
    // A file that is gone does not count.
    fs::remove_file(file(&server, "a.schem")).unwrap();
    assert!(told(&server, "/schem save c").contains("is saved"));

    server.configure("limits.default.max-schematic-mb = 0");
    assert!(told(&server, "/schem save d").contains("at most 0 MB"));
    assert!(told(&server, "/schem save b -f").contains("at most 0 MB"));
    let mut left: Vec<_> = fs::read_dir(file(&server, "")).unwrap().flatten().collect();
    left.sort_by_key(fs::DirEntry::file_name);
    let left: Vec<_> = left.iter().map(fs::DirEntry::file_name).collect();
    assert_eq!(left, ["b.schem", "c.schem", "owners.json"]);

    server.configure("limits.default.max-clipboard = 2");
    assert!(told(&server, "/schem load b").contains("At most 2 fit"));
    assert!(told(&server, "//size -c").contains("Blocks: 3"));
}

#[test]
fn hostile_names_and_files_are_refused() {
    let (server, _) = server("schem-hostile");
    server.type_line("/schem save a");
    fs::write(file(&server, "../secret.schem"), "x").unwrap();
    for name in [
        "../secret",
        "..",
        "/etc/passwd",
        "a/../../secret",
        "con",
        "\"a\\\\b\"",
        "\"\"",
    ] {
        for command in ["load", "save", "delete", "move"] {
            let told = server.type_line(&format!("/schem {command} {name}"));
            // The fault, its place and the usage.
            assert!(told.len() > 1, "{command} {name}: {told:?}");
        }
    }
    assert!(file(&server, "../secret.schem").exists());
    // Only schematics can be reached, whatever else lies there.
    assert!(told(&server, "/schem delete owners.json").contains("There is no schematic"));

    let old = told(&server, "//size -c");
    fs::write(file(&server, "junk.schem"), "junk").unwrap();
    assert!(told(&server, "/schem load junk").contains("no schematic of a format"));
    let whole = fs::read(file(&server, "a.schem")).unwrap();
    fs::write(file(&server, "cut.schem"), &whole[..whole.len() / 2]).unwrap();
    assert!(told(&server, "/schem load cut").contains("damaged"));
    assert!(
        told(&server, "/schem load structure a").contains("There is no schematic")
            || told(&server, "/schem load structure a").contains("format sponge.3")
    );
    fs::create_dir(file(&server, "folder.schem")).unwrap();
    assert!(told(&server, "/schem load folder").contains("There is no schematic"));
    assert!(told(&server, "/schem save folder -f").contains("is a folder"));
    assert!(told(&server, "/schem load a sponge.9").contains("no format sponge.9"));
    assert!(told(&server, "/schem save a sponge.1").contains("only be loaded"));
    assert_eq!(told(&server, "//size -c"), old);
}

#[cfg(unix)]
#[test]
fn links_are_only_followed_if_the_admin_says_so() {
    use std::os::unix::fs::symlink;

    let (server, _) = server("schem-links");
    server.type_line("/schem save a");
    let outside = file(&server, "../outside");
    fs::create_dir(&outside).unwrap();
    fs::copy(file(&server, "a.schem"), outside.join("b.schem")).unwrap();
    symlink(&outside, file(&server, "way")).unwrap();
    symlink(outside.join("b.schem"), file(&server, "c.schem")).unwrap();
    symlink(outside.join("new"), file(&server, "d.schem.part")).unwrap();
    for line in [
        "load way/b",
        "load c",
        "save way/x",
        "save c -f",
        "delete way/b",
        "list way",
    ] {
        assert!(
            told(&server, &format!("/schem {line}")).contains("is a link"),
            "{line}"
        );
    }
    assert!(told(&server, "/schem save d").contains("is saved"));
    assert!(!outside.join("new").exists() && !outside.join("x.schem").exists());
    assert_eq!(server.type_line("/schem list").len(), 3);

    server.configure("schematics.allow-symlinks = true");
    assert!(told(&server, "/schem load way/b").contains("3 blocks"));
    assert_eq!(server.type_line("/schem list").len(), 5);
    // A circle comes to an end.
    symlink(file(&server, ""), outside.join("circle")).unwrap();
    assert!(told(&server, "/schem list b.sch").contains("way/b.schem"));
}

#[test]
fn files_are_listed_and_suggested() {
    let (server, _) = server("schem-list");
    assert_eq!(
        server.type_line("/schem list"),
        ["Schematics", "There are none."]
    );
    for name in ["b", "\"a c\"", "old/house", "old/older/house 2"] {
        let name = name.replace("house 2", "house2");
        server.type_line(&format!("/schem save {name}"));
    }
    server.type_line("/schem save B2 structure");
    fs::write(file(&server, "notes.txt"), "x").unwrap();
    let day = std::time::Duration::from_hours(24);
    let long_ago = std::time::SystemTime::now() - day;
    let b = fs::File::options()
        .append(true)
        .open(file(&server, "b.schem"));
    b.unwrap().set_modified(long_ago).unwrap();

    let list = |line: &str| server.type_line(&format!("/schem list {line}"));
    assert_eq!(
        list(""),
        [
            "Schematics",
            "old/",
            "a c.schem · 1 KB · sponge",
            "b.schem · 1 KB · sponge",
            "B2.nbt · 1 KB · structure",
        ]
    );
    assert_eq!(
        list("old"),
        ["Schematics in old", "older/", "house.schem · 1 KB · sponge"]
    );
    assert_eq!(
        list("HOUSE"),
        [
            "Schematics with \"HOUSE\" in their name",
            "old/house.schem · 1 KB · sponge",
            "old/older/house2.schem · 1 KB · sponge",
        ]
    );
    assert!(list("-d")[2].starts_with("b."));
    assert!(list("-n")[4].starts_with("b."));
    assert_eq!(list("-p 2").len(), 1);

    let find = |name: &str| {
        let mut all = soulkit::command::spec::all(COMMANDS);
        all.find(|command| {
            command.group.is_some_and(|g| g.is_called("schem")) && command.is_called(name)
        })
        .unwrap()
    };
    let offered = |name: &str, line: &str| suggest(find(name), line, &server).texts;
    assert_eq!(offered("load", "ol"), ["old/"]);
    assert_eq!(offered("load", "a"), ["\"a c.schem\""]);
    assert_eq!(offered("load", "old/h"), ["old/house.schem"]);
    assert_eq!(offered("load", "../"), [""; 0]);
    assert_eq!(
        offered("load", "b spo"),
        ["sponge.3", "sponge.2", "sponge.1"]
    );
    assert_eq!(offered("load", "sponge.3 b."), ["b.schem"]);
    assert_eq!(offered("move", "o"), ["old/"]);
}

#[test]
fn formats_are_listed() {
    let server = Server::new("schem-formats");
    let lines = server.type_line("/schem formats");
    assert_eq!(lines.len(), 7);
    assert!(lines[1].starts_with("sponge.3"), "{lines:?}");
}

/// A structure of 200 old chests in a row, the first of which the server refuses.
fn old_chests(version: i32) -> Vec<u8> {
    let numbers = |numbers: &[i32]| Tag::List(numbers.iter().copied().map(Tag::Int).collect());
    let named = |id: &str| (Box::from("id"), Tag::String(id.to_owned()));
    let block = |x| {
        let broken = (x == 0).then(|| (Box::from("Broken"), Tag::Byte(1)));
        let data = std::iter::once(named("chest")).chain(broken).collect();
        Tag::Compound(Compound::from_iter([
            (Box::from("pos"), numbers(&[x, 0, 0])),
            (Box::from("state"), Tag::Int(0)),
            (Box::from("nbt"), Tag::Compound(data)),
        ]))
    };
    let chest = (Box::from("Name"), Tag::String("minecraft:chest".to_owned()));
    let file = Compound::from_iter([
        (Box::from("DataVersion"), Tag::Int(version)),
        (Box::from("size"), numbers(&[200, 1, 1])),
        (
            Box::from("palette"),
            Tag::List(vec![Tag::Compound(Compound::from_iter([chest]))]),
        ),
        (
            Box::from("blocks"),
            Tag::List((0..200).map(block).collect()),
        ),
    ]);
    let mut bytes = Vec::new();
    write_named("", &file, &mut bytes).unwrap();
    let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
    packed.write_all(&bytes).unwrap();
    packed.finish().unwrap()
}

#[test]
fn files_of_older_versions_are_upgraded_as_the_settings_say() {
    let (server, _) = server("schem-older");
    server.write("schematics/old.nbt", old_chests(3000));
    server.write("schematics/ancient.nbt", old_chests(1139));
    let loaded = told(&server, "/schem load old.nbt");
    assert!(loaded.contains("200 blocks"), "{loaded}");
    assert!(loaded.contains("The data of 1 chests"), "{loaded}");
    let refused = told(&server, "/schem load ancient.nbt");
    assert!(refused.contains("data version 1139"), "{refused}");
    server.configure("schematics.load-older = false");
    let refused = told(&server, "/schem load old.nbt");
    assert!(refused.contains("load-older"), "{refused}");
}

#[test]
fn files_whose_blocks_are_numbers_are_loaded() {
    let (server, _) = server("schem-numbers");
    let bytes = |bytes: [i8; 3]| Tag::ByteArray(bytes.to_vec());
    let file = Compound::from_iter([
        (Box::from("Materials"), Tag::String("Alpha".to_owned())),
        (Box::from("Width"), Tag::Short(3)),
        (Box::from("Height"), Tag::Short(1)),
        (Box::from("Length"), Tag::Short(1)),
        (Box::from("Blocks"), bytes([1, 53, -3])),
        (Box::from("Data"), bytes([0, 0, 0])),
    ]);
    let mut raw = Vec::new();
    write_named("Schematic", &file, &mut raw).unwrap();
    let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
    packed.write_all(&raw).unwrap();
    server.write("schematics/castle.schematic", packed.finish().unwrap());
    let loaded = told(&server, "/schem load castle schematic");
    assert!(loaded.contains("format legacy"), "{loaded}");
    assert!(loaded.contains("does not know: 253"), "{loaded}");
    assert!(loaded.contains("//perf neighbors on"), "{loaded}");
}

#[test]
fn loading_tells_how_far_it_is_and_can_be_cancelled() {
    let (server, _) = server("schem-cancel");
    server.write("schematics/old.nbt", old_chests(3000));
    let load = || {
        let command = &super::load::COMMAND;
        match crate::run(command, "old.nbt", server.sender, &server.state, &server) {
            Outcome::Work { task, .. } => task,
            _ => panic!("it takes a while"),
        }
    };
    let mut task = load();
    let shown = loop {
        assert!(task.step().is_none(), "it is over");
        if let Some(line) = task.progress() {
            break english(&line);
        }
    };
    assert!(shown.contains(" %"), "{shown}");
    assert_eq!(server.type_line("//cancel"), [""; 0]);
    let told: Vec<_> = task.step().unwrap().iter().map(english).collect();
    assert_eq!(told, ["Cancelled. Nothing was loaded or saved."]);
    drop(task);
    assert_eq!(server.type_line("//cancel"), ["No edit is running."]);
}
