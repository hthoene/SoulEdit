use souledit_core::common::nbt::{EncodedCompound, Limits, Tag, parse};
use souledit_core::common::pos::BlockPos;
use souledit_core::engine::{End, Summary};
use souledit_core::world::Entity;

use crate::limits::UNRESTRICTED;
use crate::testing::{Server, english};

const LIMITS: Limits = Limits::of_bytes(1 << 20);

fn entity(uuid: u128, id: &str, x: f64) -> Entity {
    let Ok(Tag::Compound(data)) = parse(&format!("{{id:\"minecraft:{id}\"}}"), LIMITS) else {
        panic!("no compound");
    };
    let data = EncodedCompound::new(&data).unwrap();
    Entity {
        uuid,
        pos: [x, 200.0, -4.5],
        data,
    }
}

/// Which of the entities a line removes, by their number.
fn gone(server: &Server, line: &str, entities: &[(&str, f64)]) -> Vec<u128> {
    assert_eq!(server.type_line(line), [""; 0], "{line}");
    let edit = server.edits.borrow_mut().pop().unwrap();
    assert!(edit.recording.is_some(), "it can be undone");
    let mut operation = edit.entities.unwrap();
    let all = entities.iter().zip(0..);
    operation.found(all.map(|(&(id, x), uuid)| entity(uuid, id, x)).collect());
    let gone = operation.removed().unwrap();
    gone.iter().map(|entity| entity.uuid).collect()
}

#[test]
fn butcher_reaches_as_far_as_told() {
    let server = Server::new("butcher");
    // The player is at x = 10.
    let mobs = [
        ("zombie", 12.5),
        ("zombie", 5_000.5),
        ("cow", 10.5),
        ("item", 10.5),
    ];
    assert_eq!(gone(&server, "/butcher", &mobs), [0, 1]);
    assert_eq!(gone(&server, "/butcher -1 -f", &mobs), [0, 1, 2]);
    assert_eq!(gone(&server, "/butcher 2 -a", &mobs), [0, 2]);
    assert_eq!(gone(&server, "/butcher 1", &mobs), [0; 0]);
    let usage = |server: &Server| server.type_line("//help butcher")[0].clone();
    assert!(usage(&server).contains("[radius=-1]"));
    server.configure("butcher.default-radius = 1");
    let mut server = server.again();
    assert!(usage(&server).contains("[radius=1]"));
    assert_eq!(gone(&server, "/butcher", &mobs), [0; 0]);
    assert_eq!(gone(&server, "/butcher -1", &mobs), [0, 1]);

    server.denied.push(UNRESTRICTED);
    assert_eq!(
        gone(&server, "/butcher -1", &mobs),
        [0],
        "no farther than allowed"
    );
    assert_eq!(
        server.type_line("/butcher 300")[0],
        "The radius 300 is too large; at most 256 is allowed for you."
    );
    server.configure("butcher.default-radius = 300");
    let server = server.again();
    assert!(usage(&server).contains("[radius=256]"));
    assert_eq!(gone(&server, "/butcher", &mobs), [0]);
}

#[test]
fn butcher_keeps_to_the_bound_of_the_server() {
    let server = Server::new("butcher-bound");
    let mobs = [("zombie", 12.5), ("zombie", 5_000.5), ("item", 5_000.5)];
    server.configure("butcher.max-radius = 3");
    let mut server = server.again();
    assert!(server.type_line("//help butcher")[0].contains("[radius=3]"));
    assert!(server.type_line("//help /brush butcher")[0].contains("[radius=3]"));
    assert_eq!(gone(&server, "/butcher", &mobs), [0]);
    assert_eq!(gone(&server, "/butcher -1", &mobs), [0]);
    assert_eq!(gone(&server, "/butcher 3", &mobs), [0]);
    let too_large = ["The radius 4 is too large; at most 3 is allowed for you."];
    assert_eq!(server.type_line("/butcher 4"), too_large);
    assert_eq!(
        gone(&server, "/remove items -1", &mobs),
        [2],
        "that is not meant"
    );

    server.held = Some("minecraft:stick");
    let too_large = ["Your brushes may have a size of at most 3."];
    assert_eq!(server.type_line("/brush butcher 4"), too_large);
    assert_ne!(server.type_line("/brush butcher"), too_large);
}

#[test]
fn remove_takes_only_what_is_named() {
    let server = Server::new("remove");
    let things = [
        "item",
        "experience_orb",
        "trident",
        "bamboo_chest_raft",
        "tnt_minecart",
        "tnt",
        "falling_block",
        "painting",
        "glow_item_frame",
        "armor_stand",
        "end_crystal",
        "text_display",
        "zombie",
        "marker",
    ]
    .map(|id| (id, 10.5));
    let names = [
        "items",
        "xp",
        "arrows",
        "boats",
        "minecarts",
        "tnt",
        "fallingblocks",
        "paintings",
        "itemframes",
        "armorstands",
        "endcrystals",
        "displays",
    ];
    for (name, number) in names.iter().zip(0..) {
        assert_eq!(
            gone(&server, &format!("/remove {name} 5"), &things),
            [number],
            "{name}"
        );
    }
    let all: Vec<u128> = (0..12).collect();
    assert_eq!(gone(&server, "/rem all -1", &things), all);
    assert!(server.type_line("/remove items")[0].contains("radius"));
}

#[test]
fn the_answer_counts_entities() {
    let server = Server::new("removing-answer");
    server.type_line("/remove items 5");
    let edit = server.edits.borrow_mut().pop().unwrap();
    let bounds = edit.recording.unwrap().bounds;
    assert_eq!(bounds.min(), BlockPos::new(5, -64, -10));
    let lines = edit.tell.unwrap().about(&Summary {
        end: End::Done,
        changed: 0,
        entities: 1_200,
        left_out: 2,
        not_loaded: 0,
        updated: 0,
        unpaid: Vec::new(),
        took_ns: 50_000_000,
    });
    let lines: Vec<_> = lines.iter().map(english).collect();
    assert_eq!(
        lines,
        [
            "1,200 entities removed in 0.1 s.",
            "2 entities were left out because you may not remove them."
        ]
    );
}
