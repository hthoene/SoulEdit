//! Files from before Minecraft 1.13, whose blocks are numbers.

use super::*;
use crate::common::nbt::Compound;
use crate::common::state::OldNumbers;

/// A file with these kinds and data values and more entries, written as text.
fn numbered(size: [u16; 3], blocks: &[(u8, u8)], more: &str) -> Vec<u8> {
    let Tag::Compound(mut tree) = parse(&format!("{{Materials:'Alpha',{more}}}"), LIMITS).unwrap()
    else {
        panic!("{more}")
    };
    for (name, size) in ["Width", "Height", "Length"].into_iter().zip(size) {
        tree.insert(name, Tag::Short(size.cast_signed()));
    }
    let bytes = |of: fn(&(u8, u8)) -> u8| {
        Tag::ByteArray(blocks.iter().map(|block| of(block).cast_signed()).collect())
    };
    for (name, bytes) in [("Blocks", bytes(|b| b.0)), ("Data", bytes(|b| b.1))] {
        if tree.get(name).is_none() {
            tree.insert(name, bytes);
        }
    }
    written(&tree)
}

fn written(tree: &Compound) -> Vec<u8> {
    let mut bytes = Vec::new();
    write_named("Schematic", tree, &mut bytes).unwrap();
    pack(&bytes)
}

fn all(server: &Server, loaded: Loaded) -> Vec<([i32; 3], Cell)> {
    let held = HeldClipboard::new(Arc::new(loaded.clipboard));
    cells(&held, &server.states)
}

#[test]
fn numbers_become_blocks_wherever_the_file_lies() {
    let mut server = Server::new();
    let numbers = OldNumbers::new(&server.states);
    let kinds = [
        (0, 0),
        (1, 0),
        (2, 0),
        (3, 0),
        (12, 0),
        (17, 0),
        (17, 4),
        (17, 8),
        (20, 0),
        (35, 0),
        (35, 14),
        (80, 0),
    ];
    let size = [37, 21, 34];
    for (seed, helpers, memory) in [(1, 0, 1 << 30), (2, 3, 1 << 30), (3, 3, 1 << 20)] {
        server.upgraders = Some(Upgraders {
            by: Arc::new(Renaming::new(helpers)),
            workers: usize::MAX,
            room: upgrade_room(memory),
        });
        let mut rng = Rng::new(seed);
        let blocks: Vec<_> = (0..size.iter().copied().map(usize::from).product())
            .map(|_| kinds[rng.below(12) as usize])
            .collect();
        // Height 250 to 270: the last blocks are in a stack of their own.
        let more = "WEOriginX:-9,WEOriginY:250,WEOriginZ:7,WEOffsetX:-3,WEOffsetY:1,WEOffsetZ:2";
        let loaded = server.load(numbered(size, &blocks, more)).unwrap();
        assert_eq!(loaded.format.name(), "legacy");
        assert_eq!(loaded.clipboard.bounds().min(), BlockPos::new(-9, 250, 7));
        assert_eq!((loaded.unknown_count, loaded.is_unjoined), (0, false));
        let found = all(&server, loaded);
        assert_eq!(found.len(), blocks.len());
        for (at, cell) in found {
            let [x, y, z] = [at[0] + 3, at[1] - 1, at[2] - 2].map(|n| usize::try_from(n).unwrap());
            let (kind, data) = blocks[(y * 34 + z) * 37 + x];
            assert_eq!(Some(cell.0), numbers.state(kind, data), "{seed}: {at:?}");
        }
    }
    assert_eq!(server.memory.used(), 0);
}

#[test]
fn data_and_entities_are_of_the_version_that_their_types_tell() {
    let server = Server::new();
    let blocks = [(54, 2), (3, 0), (1, 0), (53, 0)];
    for (chest, cow, [chest_from, cow_from]) in [
        ("minecraft:chest", "minecraft:cow", [1343, 1343]),
        ("minecraft:chest", "Cow", [1343, 169]),
        ("Chest", "minecraft:cow", [169, 1343]),
    ] {
        let more = format!(
            "TileEntities:[{{id:'{chest}',x:0,y:0,z:0,a:1}},{{id:'minecraft:sign',x:1,y:0,z:0,note:3b}}],\
             Entities:[{{id:'{cow}',Pos:[2.5d,0d,0.5d]}}]"
        );
        let loaded = server.load(numbered([4, 1, 1], &blocks, &more)).unwrap();
        assert!(loaded.is_unjoined);
        assert_eq!(loaded.left_out, LeftOut::default());
        let content = loaded.clipboard.content().unwrap();
        let cows = content.entities().unwrap();
        let data = cows[0].data.decode(LIMITS).unwrap();
        assert_eq!(data.get("From"), Some(&Tag::Int(cow_from)));
        assert_eq!(cows[0].pos, [2.5, 0.0, 0.5]);
        drop(cows);
        let found = all(&server, loaded);
        let data = found[0].1.1.as_ref().unwrap().decode(LIMITS).unwrap();
        assert_eq!(data.get("From"), Some(&Tag::Int(chest_from)));
        assert_eq!(data.get("a"), Some(&Tag::Int(1)));
        assert!(found[1..].iter().all(|(_, cell)| cell.1.is_none()));
    }
}

#[test]
fn data_of_1_9_to_1_11_comes_along_and_only_what_is_broken_or_older_is_missing() {
    let mut server = Server::new();
    let blocks = [(54, 2), (54, 2), (54, 2), (54, 2)];
    let chest = |x: i32, id: &str, more: &str| format!("{{id:'{id}',x:{x},y:0,z:0,{more}}}");
    let whole = "Items:[{id:'minecraft:stone',Count:1b,Damage:0s,Slot:0b}]";
    let load = |server: &Server, id: &str, broken: &str, entities: &str| {
        let chests = [
            chest(0, id, whole),
            chest(1, id, broken),
            chest(2, id, whole),
        ];
        let more = format!("TileEntities:[{}],Entities:[{entities}]", chests.join(","));
        server.load(numbered([4, 1, 1], &blocks, &more)).unwrap()
    };
    // 1.9 and 1.10 wrote names, 1.11 ids.
    for (id, from) in [("Chest", 169), ("minecraft:chest", 1343)] {
        let loaded = load(&server, id, "Broken:1b", "");
        assert_eq!(loaded.left_out.block_entities, 1, "{id}");
        let found = all(&server, loaded);
        for (at, is_there) in [(0, true), (1, false), (2, true), (3, false)] {
            let data = found[at].1.1.as_ref();
            assert_eq!(data.is_some(), is_there, "{id}: {at}");
            let Some(data) = data else { continue };
            let data = data.decode(LIMITS).unwrap();
            assert_eq!(data.get("From"), Some(&Tag::Int(from)));
            let id = Tag::String("minecraft:chest".to_owned());
            assert_eq!(data.get("id"), Some(&id));
        }
    }
    let count = |server: &Server, chest: &str, entity: &str| {
        let left_out = load(server, "Chest", chest, entity).left_out;
        [left_out.block_entities, left_out.entities]
    };
    // As versions before 1.9 have stored it.
    for old in [
        "Items:[{id:54s,Count:1b,Damage:0s}]",
        "Items:[{id:'minecraft:potion',Count:1b,Damage:8193s}]",
        "Items:[{id:'minecraft:spawn_egg',Count:1b,Damage:90s,tag:{display:{Name:'Pig'}}}]",
        "EntityId:'Pig'",
    ] {
        assert_eq!(count(&server, old, ""), [1, 0], "{old}");
    }
    for old in [
        "id:'Zombie',Equipment:[{},{},{},{},{}]",
        "id:'Zombie',HealF:20f",
        "id:'Zombie',Riding:{id:'Chicken'}",
        "id:'Painting',TileX:0,TileY:0,TileZ:0,Direction:2b",
        "id:'IronChest.Gold'",
    ] {
        let entity = format!("{{{old},Pos:[1d,0d,0.5d]}}");
        assert_eq!(count(&server, whole, &entity), [0, 1], "{old}");
    }
    // The same as 1.9 has stored it.
    for new in [
        "Items:[{id:'minecraft:potion',Count:1b,Damage:0s,tag:{Potion:'minecraft:water'}}]",
        "Items:[{id:'minecraft:spawn_egg',Count:1b,Damage:0s,tag:{EntityTag:{id:'Pig'}}}]",
        "SpawnData:{id:'Pig'}",
    ] {
        let entity = "{id:'Painting',Facing:2b,TileX:0,TileY:0,TileZ:0,Pos:[1d,0d,0.5d]},\
                      {id:'ShulkerBullet',Dir:1,Pos:[1d,0d,0.5d]}";
        assert_eq!(count(&server, new, entity), [0, 0], "{new}");
    }

    // A server that takes data from 1.12 on only.
    let mut renaming = Renaming::new(0);
    renaming.oldest = DataVersion(1139);
    server.upgraders = Some(Upgraders {
        by: Arc::new(renaming),
        workers: 1,
        room: upgrade_room(1 << 30),
    });
    let cow = "{id:'Cow',Pos:[1d,0d,0.5d]}";
    assert_eq!(count(&server, whole, cow), [3, 1]);
    let loaded = load(&server, "minecraft:chest", whole, "");
    assert_eq!(loaded.left_out, LeftOut::default());
}

#[test]
fn chests_side_by_side_are_double_also_across_chunks() {
    let server = Server::new();
    // Blocks 15 and 16 lie in different chunks.
    let mut blocks = [(0, 0); 20];
    for (x, data) in [(3, 2), (4, 2), (9, 3), (15, 3), (16, 3), (18, 2), (19, 3)] {
        blocks[x] = (54, data);
    }
    let loaded = server.load(numbered([20, 1, 1], &blocks, "")).unwrap();
    let found = all(&server, loaded);
    for (x, half) in [
        (3, "left"),
        (4, "right"),
        (9, "single"),
        (15, "right"),
        (16, "left"),
        (18, "single"),
        (19, "single"),
    ] {
        let text = server.states.text(found[x].1.0).to_string();
        assert!(text.contains(&format!("type={half}")), "{x}: {text}");
    }
}

#[test]
fn numbers_no_version_had_become_air_and_are_told() {
    let server = Server::new();
    let blocks = [(1, 0), (253, 0), (3, 0), (1, 0), (3, 0)];
    // The first of two blocks has the high half; a byte more than needed does no harm.
    for high in ["AddBlocks:[B;0b,32b,0b,0b]", "Add:[B;0b,0b,2b,0b,0b]"] {
        let loaded = server.load(numbered([5, 1, 1], &blocks, high)).unwrap();
        assert_eq!(loaded.unknown, ["253", "515"], "{high}");
        assert_eq!(loaded.unknown_count, 2);
        let found: Vec<_> = all(&server, loaded).iter().map(|(_, c)| c.0).collect();
        let expected = ["stone", "air", "air", "stone", "dirt"].map(|text| server.state(text));
        assert_eq!(found, expected, "{high}");
    }
}

#[test]
fn old_files_that_contradict_themselves_are_refused() {
    let mut server = Server::new();
    let blocks = [(1, 0), (54, 2)];
    let load = |server: &Server, more: &str| server.load(numbered([2, 1, 1], &blocks, more));
    assert!(load(&server, "").is_ok());
    for more in [
        "Data:[B;0b]",
        "Data:[B;0b,0b,0b]",
        "Data:0b",
        "Blocks:[B;1b]",
        "Blocks:[B;1b,1b,1b]",
        "AddBlocks:[B;]",
        "Add:[B;0b]",
        "Add:[B;0b,0b],AddBlocks:[B;0b]",
        "TileEntities:[{id:'Chest',x:2,y:0,z:0}]",
        "TileEntities:[{id:'Chest',x:0,y:0}]",
        "WEOriginX:2147483647",
    ] {
        let result = load(&server, more);
        assert!(
            matches!(result, Err(FormatError::Damaged)),
            "{more}: {result:?}"
        );
    }
    let none = server.load(numbered([2, 1, 1], &[], ""));
    assert!(matches!(none, Err(FormatError::NoBlocks)));
    let pocket = unpack(&numbered([2, 1, 1], &blocks, ""));
    let at = pocket.windows(5).position(|w| w == b"Alpha").unwrap();
    let mut other = pocket.clone();
    other[at..at + 5].copy_from_slice(b"Beta!");
    assert!(matches!(
        server.load(pack(&other)),
        Err(FormatError::Unknown)
    ));

    // Any answer is fine for a damaged file as long as there is one.
    let more = "AddBlocks:[B;0b],TileEntities:[{id:'Chest',x:1,y:0,z:0}],Entities:[]";
    let whole = unpack(&numbered([2, 1, 1], &blocks, more));
    for end in 0..whole.len() {
        assert!(server.load(pack(&whole[..end])).is_err(), "{end}");
    }
    let mut rng = Rng::new(9);
    for _ in 0..3_000 {
        let mut damaged = whole.clone();
        for _ in 0..=rng.below(3) {
            let at = rng.below(u32::try_from(whole.len()).unwrap()) as usize;
            damaged[at] = rng.next_u64().to_le_bytes()[0];
        }
        let _ = server.load(pack(&damaged));
    }

    let mut renaming = Renaming::new(0);
    renaming.most_entities = 0;
    server.upgraders = Some(Upgraders {
        by: Arc::new(renaming),
        workers: 1,
        room: upgrade_room(1 << 30),
    });
    // Only the data that says what a block is goes to the server with it.
    let chest = "TileEntities:[{id:'Chest',x:1,y:0,z:0}]";
    assert!(load(&server, chest).is_ok());
    let banner = numbered(
        [1, 1, 1],
        &[(176, 0)],
        "TileEntities:[{id:'Banner',x:0,y:0,z:0,Base:1}]",
    );
    assert!(matches!(
        server.load(banner),
        Err(FormatError::UpgradeTooLarge)
    ));
    server.upgraders = None;
    assert!(matches!(load(&server, ""), Err(FormatError::NotUpgraded)));
    assert_eq!(server.memory.used(), 0);
}
