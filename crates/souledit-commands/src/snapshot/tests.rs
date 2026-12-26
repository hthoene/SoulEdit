//! Snapshots are found, chosen and brought back as a player types it.

use souledit_core::sim::{BackupChunk, BackupSection, anvil_region, zip};
use souledit_core::snapshot::ServerBackups;

use crate::testing::Server;
use crate::testing::world::{at, empty, ids, put, run, select};

/// The region files of a world that is all of one block around 0, 0, with a cow.
fn world(name: &str) -> Vec<(&'static str, Vec<u8>)> {
    let chunk = BackupChunk {
        at: [0, 0],
        version: 4000,
        sections: vec![BackupSection::of(0, &[name], "minecraft:desert")],
        block_entities: Vec::new(),
        entities: vec!["{id:'minecraft:cow',Pos:[3.5d,1d,3.5d],UUID:[I;0,0,0,7]}".to_owned()],
    };
    vec![
        (
            "region/r.0.0.mca",
            anvil_region(&[(chunk.pos(), chunk.anvil())], 2),
        ),
        (
            "entities/r.0.0.mca",
            anvil_region(&[(chunk.pos(), chunk.entities())], 2),
        ),
    ]
}

/// A server with three snapshots of the world, one of which is packed.
fn server(name: &str) -> Server {
    let server = Server::new(name);
    server.configure("[snapshots]\ntime-zone = 'UTC'");
    for (folder, block) in [
        ("2026-01-01", "minecraft:stone"),
        ("2026-01-03", "minecraft:sand"),
    ] {
        for (path, bytes) in world(block) {
            server.write(&format!("backups/{folder}/world/{path}"), bytes);
        }
    }
    let files: Vec<_> = world("minecraft:dirt")
        .into_iter()
        .map(|(path, bytes)| (format!("world/{path}"), bytes))
        .collect();
    let files: Vec<_> = files
        .iter()
        .map(|(path, bytes)| (&path[..], &bytes[..]))
        .collect();
    server.write("backups/world-2026-01-02_18-30-00.zip", zip(&files, true));
    select(&server, [0, 0, 0], [20, 1, 3]);
    server
}

#[test]
fn a_selection_comes_back_from_the_newest_or_the_chosen_one() {
    let server = server("restore");
    let mut world = empty();
    put(&mut world, [1, 2, 1], "glass");
    let told = run(&server, &mut world, "/restore");
    assert!(told[0].starts_with("128 blocks changed"), "{told:?}");
    assert_eq!(
        told[1..],
        [
            "From the snapshot 2026-01-03 of 2026-01-03 00:00:00.",
            "1 chunks are not in the snapshot and stay as they are.",
        ]
    );
    assert_eq!(
        (at(&world, [15, 1, 3]), at(&world, [16, 0, 0])),
        ("sand".into(), "air".into())
    );
    assert_eq!(at(&world, [1, 2, 1]), "glass");
    assert_eq!(ids(&mut world), []);

    let chosen = server.type_line("/snap use world-2026-01-02_18-30-00");
    let expected = "The snapshot is now world-2026-01-02_18-30-00.zip of 2026-01-02 18:30:00. \
                    /restore brings your selection back.";
    assert_eq!(chosen, [expected]);
    run(&server, &mut world, "//restore -be");
    assert_eq!(at(&world, [15, 1, 3]), "dirt");
    assert_eq!(ids(&mut world), [7]);
    // It is there already.
    run(&server, &mut world, "/restore -e 2026-01-01");
    assert_eq!(
        (at(&world, [0, 0, 0]), ids(&mut world)),
        ("stone".into(), vec![7])
    );
    run(&server, &mut world, "/restore latest");
    assert_eq!(at(&world, [0, 0, 0]), "sand");
}

#[test]
fn snapshots_are_listed_and_chosen_by_number_and_date() {
    let server = server("snapshots");
    let chosen = || {
        server
            .state
            .sessions
            .get(server.sender)
            .with(|s| s.snapshot.clone())
    };
    server.type_line("/snapshot sel 3");
    assert_eq!(chosen().as_deref(), Some("2026-01-01"));
    let list = server.type_line("/snapshot list");
    assert_eq!(list[0], "Snapshots · 3");
    assert!(
        list[1].starts_with("1. 2026-01-03 · 2026-01-03 00:00:00 · "),
        "{list:?}"
    );
    assert!(list[2].starts_with("2. world-2026-01-02_18-30-00.zip · 2026-01-02 18:30:00 · "));
    // The numbers stay those of the list.
    for (path, bytes) in world("minecraft:mud") {
        server.write(&format!("backups/2026-01-04/world/{path}"), bytes);
    }
    for (line, expected) in [
        ("sel 1", "2026-01-03"),
        ("before 2026-01-03", "world-2026-01-02_18-30-00.zip"),
        ("before 2026-01-02 6pm", "2026-01-01"),
        ("after 2026-01-03", "2026-01-04"),
        ("after jan 1 2026", "world-2026-01-02_18-30-00.zip"),
    ] {
        server.type_line(&format!("/snapshot {line}"));
        assert_eq!(chosen().as_deref(), Some(expected), "{line}");
    }
    assert_eq!(
        server.type_line("/snapshot sel 9"),
        ["The list has only 3 snapshots."]
    );
    let none = "There is no snapshot of this world before 2025-01-01.";
    assert_eq!(server.type_line("/snapshot before 2025-01-01"), [none]);
    assert!(chosen().is_some());
    let latest = "/restore takes the newest snapshot again: 2026-01-04 of 2026-01-04 00:00:00.";
    assert_eq!(server.type_line("/snapshot use latest"), [latest]);
    assert_eq!(chosen(), None);
    // Far in the east a day begins earlier.
    server.type_line("/souledit tz +08:00");
    let told = server.type_line("/snapshot after 2026-01-03");
    assert!(
        told[0].contains("world-2026-01-02_18-30-00.zip of 2026-01-03 02:30:00"),
        "{told:?}"
    );
    server.type_line("/snapshot before 2026-01-03 02:00");
    assert_eq!(chosen().as_deref(), Some("2026-01-01"));
}

#[test]
fn what_cannot_be_brought_back_is_told() {
    let server = server("no-snapshots");
    let mut world = empty();
    let mut told = |line: &str| run(&server, &mut world, line);
    assert_eq!(
        told("/restore x"),
        ["There is no snapshot x. /snapshot list shows them all."]
    );
    server.write("backups/2026-01-09.zip", b"PK");
    let damaged = "The snapshot 2026-01-09.zip is damaged or cut off. Nothing was changed.";
    assert_eq!(told("/restore 2026-01-09"), [damaged]);
    let passed = "These snapshots cannot be read and were passed over: 2026-01-09.zip";
    assert!(told("/restore").contains(&passed.to_owned()));
    server.write("backups/2026-01-08/other/region/r.0.0.mca", b"");
    let other =
        "The snapshot 2026-01-08 does not hold this world. /snapshot list shows those that do.";
    assert_eq!(told("/restore 2026-01-08"), [other]);
    server.configure("snapshots.folder = 'nowhere'");
    let server = server.again();
    let folder = "There is no folder with snapshots. An admin can set it with snapshots.folder in config.toml.";
    assert_eq!(run(&server, &mut world, "/restore"), [folder]);
    server.configure("snapshots.folder = ''");
    let off = "Snapshots are switched off: snapshots.folder is empty in config.toml.";
    for line in ["/restore", "/snapshot list", "/snapshot use latest"] {
        assert_eq!(server.type_line(line)[0], off);
    }
}

#[test]
fn a_missing_grant_is_named_where_it_matters() {
    let mut server = server("not-granted");
    server.backups = ServerBackups::NotGranted;
    let hint = "SoulEdit may not read the backups of the server yet. An operator allows it with \
                /wasm grant souledit backups.read.";
    let mut world = empty();
    // There are some in the folder.
    let told = run(&server, &mut world, "/restore");
    assert!(!told.iter().any(|line| line == hint), "{told:?}");
    for line in ["/snapshot list", "/snapshot before 2025-01-01"] {
        assert_eq!(server.type_line(line).last().unwrap(), hint, "{line}");
    }
    let told = run(&server, &mut world, "/restore x");
    assert_eq!(told.last().unwrap(), hint);
}
