//! Several clipboards at once, and what the player has saved.

use std::collections::BTreeSet;
use std::time::SystemTime;

use souledit_core::sim::SimWorld;
use souledit_core::trace::Sight;

use super::{as_other, file, server, told};
use crate::session::Sessions;
use crate::testing::Server;
use crate::testing::world::{at, block, carry_out, empty, put, run, select};

/// Where the blocks of [`folder`] were copied; pasted where the player stands they lie there too.
const HERE: [i32; 3] = [12, 64, -5];

/// Saves a stair of sand, of stone and of dirt in a folder, and an empty clipboard.
fn folder(name: &str) -> (Server, SimWorld) {
    let (server, _) = server(name);
    let mut world = empty();
    for name in ["sand", "stone", "dirt"] {
        put(&mut world, HERE, name);
        select(&server, HERE, HERE);
        run(&server, &mut world, "//copy");
        told(&server, &format!("/schem save heap/{name}"));
    }
    told(&server, "/clearclipboard");
    (server, empty())
}

/// The same server with other random choices.
fn seeded(server: Server, seed: u64) -> Server {
    server.seed.set(seed);
    server.again()
}

#[test]
fn each_paste_takes_one_by_its_seed_and_says_which() {
    let (mut server, mut world) = folder("several-paste");
    let loaded = told(&server, "/schem loadall heap");
    assert!(loaded.starts_with("You have 3 clipboards now."), "{loaded}");
    let mut seen = BTreeSet::new();
    for seed in 0..30 {
        server = seeded(server, seed);
        let lines = run(&server, &mut world, "//paste").join(" ");
        let now = at(&world, HERE);
        assert!(
            lines.contains(&format!("This was heap/{now}.schem.")),
            "{lines}"
        );
        put(&mut world, HERE, "air");
        seen.insert(now);
    }
    assert_eq!(seen.len(), 3, "{seen:?}");

    // What needs one takes the first by name.
    let size = told(&server, "//size -c");
    assert!(
        size.contains("Of your 3 clipboards this took the first one, heap/dirt.schem."),
        "{size}"
    );
    select(&server, HERE, HERE);
    let set = run(&server, &mut world, "//set #clipboard").join(" ");
    assert_eq!(at(&world, HERE), "dirt");
    assert!(set.contains("this took the first one"), "{set}");
    // A copy takes the place of all.
    run(&server, &mut world, "//copy");
    assert!(!told(&server, "//size -c").contains("clipboards"));
}

#[test]
fn turning_turns_all_and_place_ignores_it() {
    let (mut server, mut world) = folder("several-turn");
    told(&server, "/schem loadall heap/");
    server.type_line("//rotate 180");
    server.type_line("//flip up");
    for seed in 0..12 {
        server = seeded(server, seed);
        run(&server, &mut world, "//paste");
        assert_ne!(at(&world, [8, 64, -5]), "air", "seed {seed}");
        put(&mut world, [8, 64, -5], "air");
        run(&server, &mut world, "//place");
        assert_ne!(at(&world, HERE), "air", "seed {seed}");
        put(&mut world, HERE, "air");
    }
    // With -r each paste has a turn of its own.
    told(&server, "/schem loadall heap -r");
    let places = [HERE, [8, 64, -5], [10, 64, -3], [10, 64, -7]];
    let mut seen = BTreeSet::new();
    for seed in 0..40 {
        server = seeded(server, seed);
        run(&server, &mut world, "//paste");
        let hit = places.iter().position(|&place| at(&world, place) != "air");
        put(&mut world, places[hit.unwrap()], "air");
        seen.insert(hit);
    }
    assert_eq!(seen.len(), 4);
}

#[test]
fn a_file_that_changes_or_goes_is_no_clipboard_any_more() {
    let (mut server, mut world) = folder("several-lost");
    told(&server, "/schem loadall heap");
    // Another block: the same size, but not the same file.
    std::fs::copy(
        file(&server, "heap/dirt.schem"),
        file(&server, "heap/sand.schem"),
    )
    .unwrap();
    std::fs::remove_file(file(&server, "heap/stone.schem")).unwrap();
    let mut lost = 0;
    for seed in 0..30 {
        server = seeded(server, seed);
        let lines = run(&server, &mut world, "//paste").join(" ");
        if lines.contains("no longer one of your clipboards. Nothing was pasted.") {
            assert_eq!(at(&world, HERE), "air");
            lost += 1;
        } else {
            assert_eq!(at(&world, HERE), "dirt", "{lines}");
            put(&mut world, HERE, "air");
        }
    }
    assert_eq!(lost, 2);
    assert!(!told(&server, "//size -c").contains("clipboards"));
}

#[test]
fn files_that_cannot_be_read_and_too_many_are_refused() {
    let (server, _) = folder("several-wrong");
    server.write("schematics/heap/a.schem", "no schematic");
    let loaded = told(&server, "/schem loadall heap");
    assert!(loaded.contains("You have 3 clipboards"), "{loaded}");
    assert!(
        loaded.contains("left out: 1, such as heap/a.schem"),
        "{loaded}"
    );
    server.write("schematics/broken/a.schem", "no schematic");
    let none = told(&server, "/schem loadall broken");
    assert!(none.contains("Your clipboard is as it was"), "{none}");
    assert!(told(&server, "//size -c").contains("Of your 3 clipboards"));

    let one = told(&server, "/schem loadall heap/sand");
    assert!(
        one.starts_with("heap/sand.schem is in your clipboard."),
        "{one}"
    );
    server.configure("[limits.default]\nmax-clipboards = 3");
    let many = told(&server, "/schem loadall heap");
    assert!(many.contains("at most 3 clipboards"), "{many}");
}

#[test]
fn clipboards_are_taken_out_one_by_one() {
    let (mut server, mut world) = folder("several-unload");
    told(&server, "/schem loadall heap");
    server.type_line("//rotate 180");
    let list = server.type_line("/schem unload");
    assert_eq!(
        list[1..],
        ["heap/dirt.schem", "heap/sand.schem", "heap/stone.schem"]
    );
    assert!(told(&server, "/schem unload heap/oak").contains("not one of your clipboards"));
    // The first one: the next has to be there at once, turned as before.
    let left = told(&server, "/schem unload heap/dirt");
    assert!(left.ends_with("Left: 2."), "{left}");
    assert!(told(&server, "//size -c").contains("first one, heap/sand.schem"));
    told(&server, "/schem unload heap/stone.schem");
    server = seeded(server, 9);
    run(&server, &mut world, "//paste");
    assert_eq!(at(&world, [8, 64, -5]), "sand");
    assert_eq!(told(&server, "/schem unload"), "The clipboard is empty.");
    assert!(told(&server, "/schem clear").contains("The clipboard is empty."));
}

#[test]
fn a_brush_takes_another_one_at_each_click() {
    let (mut server, mut world) = folder("several-brush");
    told(&server, "/schem loadall heap");
    server.held = Some("minecraft:stick");
    let bound = told(&server, "/brush clipboard");
    assert!(!bound.contains("first one"), "{bound}");
    told(&server, "/clearclipboard");
    let mut seen = BTreeSet::new();
    for seed in 0..20 {
        let ground = block([3, 70, 3]);
        server.sight = Some(Sight {
            at: ground,
            before: ground.offset([0, 1, 0]),
            state: None,
            is_hit: true,
        });
        server = seeded(server, seed);
        assert_eq!(server.click("minecraft:stick"), [""; 0]);
        let edit = server.edits.borrow_mut().pop().unwrap();
        let lines = carry_out(edit, &mut world);
        let now = at(&world, [3, 71, 3]);
        assert_eq!(lines, [format!("This was heap/{now}.schem.")]);
        put(&mut world, [3, 71, 3], "air");
        seen.insert(now);
    }
    assert_eq!(seen.len(), 3);
}

#[test]
fn clipboards_outlive_their_player_and_those_of_older_files_too() {
    let (server, mut world) = folder("several-saved");
    told(&server, "/schem loadall heap -r");
    server.type_line("//rotate 180");
    let sessions = &server.state.sessions;
    let save = || {
        let slot = sessions.get(server.sender);
        let mut saving = Sessions::saving(&slot, SystemTime::now());
        while !sessions.go_on(&mut saving).unwrap() {}
    };
    let path = |sessions: &Sessions| {
        let own = "00000000-0000-0000-0000-000000000001/session.json";
        sessions.folder().join(own)
    };
    save();
    // As after a restart.
    let back = || {
        sessions.quit(server.sender);
        save();
        let slot = sessions.join(server.sender);
        server.state.load_session(&slot, SystemTime::now()).unwrap();
    };
    back();
    let list = server.type_line("/schem unload");
    assert_eq!(list.len(), 4, "{list:?}");
    let slot = sessions.get(server.sender);
    let (first, is_at_random) = slot.with(|session| {
        let all = session.clipboards().unwrap();
        (all.first().clone(), all.is_at_random())
    });
    assert!(is_at_random);
    assert_eq!(
        first.bounds_at(block([10, 64, -5])).min(),
        block([8, 64, -5])
    );

    // A file of the version before knows a single one.
    sessions.quit(server.sender);
    save();
    let text = std::fs::read_to_string(path(sessions)).unwrap();
    let mut old: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(
        old.as_object_mut()
            .unwrap()
            .remove("more-clipboards")
            .is_some()
    );
    std::fs::write(path(sessions), old.to_string()).unwrap();
    let slot = sessions.join(server.sender);
    server.state.load_session(&slot, SystemTime::now()).unwrap();
    run(&server, &mut world, "//paste");
    assert_eq!(at(&world, [8, 64, -5]), "dirt");
    assert!(told(&server, "/schem unload").contains("empty"));
}

#[test]
fn blocks_that_can_be_read_again_give_their_memory_back() {
    const SIDE: i32 = 32;
    /// More than two of the schematics take, less than all.
    const MEMORY: usize = 60_000;
    let mut server = Server::with_memory("several-memory", MEMORY);
    let kinds = ["stone", "dirt", "sand", "oak_log"];
    let mut worlds = Vec::new();
    for name in 0..6_u32 {
        let mut world = empty();
        // In no order, so that they take room.
        let mut number = name + 1;
        for index in 0..SIDE.pow(3) {
            number = number.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let place = [index % SIDE, index / SIDE % SIDE, index / SIDE / SIDE];
            put(
                &mut world,
                place,
                kinds[(number >> 16) as usize % kinds.len()],
            );
        }
        select(&server, [0, 0, 0], [SIDE - 1; 3]);
        run(&server, &mut world, "//copy");
        told(&server, &format!("/schem save large/{name}"));
        worlds.push(world);
    }
    server.type_line("/clearclipboard");
    let memory = std::sync::Arc::clone(&server.state.clipboards);
    assert_eq!(memory.used(), 0);
    told(&server, "/schem loadall large");
    let one = memory.used();
    assert!(one * 2 < MEMORY && MEMORY < one * 6, "{one}");
    for seed in 0..20 {
        server = seeded(server, seed);
        let mut pasted = empty();
        let lines = run(&server, &mut pasted, "//paste -o").join(" ");
        let name = lines.split("large/").nth(1).unwrap();
        let from = &worlds[usize::from(name.as_bytes()[0] - b'0')];
        for place in [[0, 0, 0], [5, 9, 31], [31, 31, 31]] {
            assert_eq!(at(&pasted, place), at(from, place));
        }
        assert!(memory.used() <= MEMORY / 2 + one, "{}", memory.used());
    }
    let on_disk = file(&server, "../temp/copies");
    assert!(!on_disk.exists() || on_disk.read_dir().unwrap().next().is_none());
}

#[test]
fn a_lazy_copy_takes_entities_along() {
    let (server, _) = server("lazy");
    let mut world = empty();
    put(&mut world, HERE, "stone");
    let pig = crate::testing::world::entity(1, "pig", [12.5, 64.0, -4.5]);
    world.all_entities().push(pig);
    select(&server, HERE, HERE);
    let told = run(&server, &mut world, "//lazycopy");
    assert_eq!(told, ["1 blocks and 1 entities are in your clipboard."]);
    let told = run(&server, &mut world, "//lazycut -e");
    assert_eq!(told[0], "1 blocks are in your clipboard.");
    assert_eq!(at(&world, HERE), "air");
    assert_eq!(world.all_entities().len(), 1);
}

#[test]
fn deleting_all_asks_and_leaves_the_files_of_others() {
    let (mut server, _) = folder("delete-all");
    told(&server, "/schem load heap/sand");
    as_other(&mut server, |server| {
        told(server, "/schem save heap/theirs");
    });
    server.write("schematics/heap/admin.schem", "whoever");
    let mine = server.type_line("/schem list mine");
    assert_eq!(mine.len(), 4, "{mine:?}");
    assert_eq!(server.type_line("/schem list mine -f structure").len(), 2);
    assert_eq!(server.type_line("/schem show global -f sponge.2").len(), 6);
    assert_eq!(server.type_line("/schem list global -f litematic").len(), 2);
    assert!(told(&server, "/schem list -f what").contains("There is no format what."));

    let asked = told(&server, "/schem delete *");
    assert!(
        asked.contains("all schematics that you have saved: 3."),
        "{asked}"
    );
    assert!(asked.contains("//confirm"), "{asked}");
    assert!(file(&server, "heap/sand.schem").exists());
    assert_eq!(told(&server, "//confirm"), "Schematics deleted: 3.");
    for (name, is_left) in [
        ("sand", false),
        ("stone", false),
        ("theirs", true),
        ("admin", true),
    ] {
        let path = file(&server, &format!("heap/{name}.schem"));
        assert_eq!(path.exists(), is_left, "{name}");
    }
    let nothing = told(&server, "/schem delete *");
    assert!(
        nothing.contains("no schematics that you have saved"),
        "{nothing}"
    );
    server.configure("confirm.delete-schematics = false");
    as_other(&mut server, |server| {
        assert_eq!(told(server, "/schem delete *"), "Schematics deleted: 1.");
    });
}
