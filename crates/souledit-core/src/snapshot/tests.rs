//! What stands in a backup comes back, whatever form it has, and a damaged one does no harm.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::{Backup, BackupError, Backups, OpenBackup, ServerBackups};
use super::{Choice, ChunkError, Findings, Places, RestoreOrder, Search, SnapshotError};
use super::{Unpacked, Zone, restore};
use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::nbt::{Compound, Limits, Tag, read_named, write_named};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos, SectionPos};
use crate::common::section::SectionContent;
use crate::common::state::DataVersion;
use crate::common::tables::Tables;
use crate::common::testing::{Rng, side_by_side};
use crate::op::{ColumnOperation, Operation, SearchStep};
use crate::sim::{BackupChunk, BackupSection, Renaming, anvil_region, own_region};
use crate::sim::{numbered_chunk, state_list, states, states_of, tar, zip};
use crate::upgrade::{UpgradeRoom, Upgraders};
use crate::world::{Entity, OldWorld};

const OVERWORLD: &str = "world/dimensions/minecraft/overworld";
const NOW: i32 = 4000;

/// A folder that goes with the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "souledit-snapshots-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(path.join("backups")).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.0.join("backups").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// No operation here looks at the world.
struct Unseen;

impl OldWorld for Unseen {
    fn section(&self, _: SectionPos) -> Option<&SectionContent> {
        None
    }
}

/// What is asked for.
struct Asked {
    world: &'static str,
    choice: Choice,
    bounds: BlockBox,
    entities: Option<u64>,
    is_upgraded: bool,
    is_denied: bool,
    most_unpacked: u64,
    server: ServerBackups,
}

impl Asked {
    /// The chunk at 0, 0 from the lowest block up.
    fn chunk() -> Self {
        Self {
            world: OVERWORLD,
            choice: Choice::Latest,
            bounds: BlockBox::new(BlockPos::new(0, -64, 0), BlockPos::new(15, 63, 15)),
            entities: Some(10),
            is_upgraded: true,
            is_denied: false,
            most_unpacked: 1 << 30,
            server: ServerBackups::InFolder,
        }
    }
}

struct Restored {
    /// By chunk and height, "keep" where nothing changes.
    sections: Vec<(ChunkPos, SectionContent)>,
    entities: Vec<Entity>,
    findings: Findings,
}

fn tables() -> Tables {
    Tables {
        states: Arc::new(states()),
        biomes: Arc::new(BiomeTable::new(["minecraft:plains", "minecraft:desert"])),
        entity_types: Arc::new([]),
        placeable: Arc::default(),
    }
}

fn run(folder: &Path, asked: Asked) -> Restored {
    let room = Arc::new(UpgradeRoom::default());
    room.limit(1 << 30);
    let mut renaming = Renaming::new(0);
    renaming.is_denied = asked.is_denied;
    let upgraders = Upgraders {
        by: Arc::new(renaming),
        workers: 1,
        room,
    };
    let unpacked = folder.join("temp");
    let mut order = restore(RestoreOrder {
        search: Search {
            folder: folder.join("backups"),
            places: Places::new(asked.world),
            server: asked.server,
        },
        choice: asked.choice,
        zone: Zone::Named("UTC".to_owned()),
        shape: Arc::new(asked.bounds),
        biomes: true,
        entities: asked.entities,
        tables: tables(),
        upgraders: asked.is_upgraded.then_some(upgraders),
        unpacked: Unpacked::new(unpacked.clone(), asked.most_unpacked),
    });
    let Operation::Search(search) = &mut order.operation else {
        panic!("it has to look first");
    };
    let mut sections = Vec::new();
    if let SearchStep::Go(Operation::Column(op)) = search.whole_step(&[], &Unseen) {
        for at in asked.bounds.chunks() {
            sections.extend(column(&*op, at, &asked.bounds));
        }
    }
    let mut entities = order.entities.take();
    let entities = entities.as_mut().map(|all| all.added().unwrap());
    let restored = Restored {
        sections,
        entities: entities.unwrap_or_default(),
        findings: order.report.take(),
    };
    drop(order);
    assert!(!unpacked.exists(), "unpacked files stay behind");
    restored
}

/// Computes a chunk at once and in parts, which has to come to the same.
fn column(
    op: &dyn ColumnOperation,
    at: ChunkPos,
    bounds: &BlockBox,
) -> Vec<(ChunkPos, SectionContent)> {
    let compute = || {
        let heights = bounds.section_heights();
        let mut new: Vec<_> = heights.map(SectionContent::keep).collect();
        op.compute(at, &Unseen, &mut new);
        new
    };
    let whole = compute();
    while op.prepare(at, &Unseen) {}
    let parts = compute();
    for (one, other) in whole.iter().zip(&parts) {
        assert_eq!(one.blocks, other.blocks);
        assert_eq!(one.block_entities, other.block_entities);
        assert_eq!(one.biomes, other.biomes);
    }
    whole.into_iter().map(|section| (at, section)).collect()
}

impl Restored {
    /// The state of a block as text; "keep" if it stays.
    fn block(&self, at: [i32; 3]) -> String {
        let at = BlockPos::new(at[0], at[1], at[2]);
        let (chunk, y) = (at.section().chunk(), at.section().y);
        let mut all = self.sections.iter();
        let section = all.find(|(at, section)| *at == chunk && section.y == y);
        let state = section.unwrap().1.blocks.get(at.index());
        if state == crate::common::state::StateId::KEEP {
            return "keep".to_owned();
        }
        states().text(state).to_string()
    }

    fn biome(&self, y: i32) -> Option<BiomeId> {
        let mut all = self.sections.iter();
        let (_, section) = all.find(|(_, section)| section.y == y)?;
        section.biomes.as_ref()?.as_uniform()
    }

    fn data(&self) -> Vec<Tag> {
        let sections = self.sections.iter();
        let all = sections.flat_map(|(_, section)| &section.block_entities);
        let limits = Limits::of_bytes(1 << 20);
        all.map(|entity| Tag::Compound(entity.data.decode(limits).unwrap()))
            .collect()
    }

    fn left(&self) -> Vec<(ChunkError, usize)> {
        let left = self.findings.left.iter();
        left.map(|(error, chunks)| (*error, chunks.len())).collect()
    }
}

const COW: &str = "{id:'minecraft:cow',Pos:[3.5d,1d,3.5d],UUID:[I;1,2,3,4]}";

/// A chunk with something of everything, from the height -16 to 15.
fn chunk(version: i32) -> BackupChunk {
    BackupChunk {
        at: [0, 0],
        version,
        sections: vec![
            BackupSection::of(-1, &["minecraft:stone"], "minecraft:plains"),
            BackupSection::of(
                0,
                &[
                    "minecraft:chest[facing=east,type=single]",
                    "minecraft:oak_log[axis=x]",
                    "minecraft:sand",
                ],
                "minecraft:desert",
            ),
        ],
        block_entities: vec![
            "{id:'minecraft:chest',x:0,y:0,z:0,Lock:'a',keepPacked:0b}".to_owned(),
        ],
        entities: vec![COW.to_owned()],
    }
}

/// The files of a world with that chunk; the region files have this ending.
fn world(root: &str, chunk: &BackupChunk, ending: &str) -> Vec<(String, Vec<u8>)> {
    let at = chunk.pos();
    if ending != "mca" {
        let is_old = ending == "vwr";
        // Another server had other numbers.
        let table = states();
        let mut files = vec![
            (
                format!("{root}/region/r.0.0.{ending}"),
                own_region(&[(at, chunk.own(&table))], is_old),
            ),
            (
                format!("{root}/entities/r.0.0.{ending}"),
                own_region(&[(at, chunk.entities())], is_old),
            ),
        ];
        if chunk.version != NOW {
            let table = states_of(DataVersion(chunk.version));
            let folder = root.split('/').next().unwrap();
            let name = format!("{folder}/soulshale/ids-{}.txt.zst", chunk.version);
            files.push((name, state_list(&table)));
        }
        return files;
    }
    let mut files = vec![(
        format!("{root}/region/r.0.0.mca"),
        anvil_region(&[(at, chunk.anvil())], 2),
    )];
    if chunk.version >= 2844 {
        let entities = anvil_region(&[(at, chunk.entities())], 3);
        files.push((format!("{root}/entities/r.0.0.mca"), entities));
    }
    files
}

fn borrowed(files: &[(String, Vec<u8>)]) -> Vec<(&str, &[u8])> {
    let files = files.iter();
    files.map(|(name, bytes)| (&name[..], &bytes[..])).collect()
}

#[track_caller]
fn assert_all_there(restored: &Restored, version: i32) {
    let error = &restored.findings.error;
    assert!(error.is_none(), "{error:?}");
    assert_eq!(restored.left(), []);
    let chest = "minecraft:chest[facing=east,type=single]";
    assert_eq!(restored.block([0, 0, 0]), chest);
    assert_eq!(restored.block([1, 0, 0]), "minecraft:oak_log[axis=x]");
    assert_eq!(restored.block([2, 0, 0]), "minecraft:sand");
    // The 4096th block.
    assert_eq!(restored.block([15, 15, 15]), chest);
    let from = if version < NOW {
        format!(",From:{version}")
    } else {
        String::new()
    };
    let data = format!("{{Lock:'a',id:'minecraft:chest'{from}}}");
    let data = crate::common::nbt::parse(&data, Limits::of_bytes(1 << 20)).unwrap();
    assert_eq!(restored.data(), [data]);
    let [cow] = &restored.entities[..] else {
        panic!("{:?}", restored.entities);
    };
    assert_eq!(
        (cow.uuid, cow.pos),
        (1 << 96 | 2 << 64 | 3 << 32 | 4, [3.5, 1.0, 3.5])
    );
    // Above everything that was stored there was nothing; what lay below is not known.
    if version >= 2844 {
        assert_eq!(restored.block([0, -1, 0]), "minecraft:stone");
        assert_eq!(restored.block([0, -17, 0]), "keep");
        assert_eq!(restored.block([0, 16, 0]), "keep");
        assert_eq!(restored.biome(0), Some(BiomeId::new(1).unwrap()));
    } else {
        assert_eq!(restored.block([0, 16, 0]), "minecraft:air");
        assert_eq!(restored.biome(0), None);
        assert_eq!(restored.findings.without_biomes.len(), 1);
    }
}

#[test]
fn every_kind_of_copy_gives_everything_back() {
    let names = [
        "a folder",
        "a zip",
        "a packed zip",
        "a tar",
        "a packed tar",
        "a list of Soulshale",
    ];
    let cases = names
        .into_iter()
        .flat_map(|name| ["mca", "swr", "vwr"].map(|ending| (name, ending)));
    side_by_side(cases, |(name, ending)| {
        let folder = Folder::new();
        let files = world(&format!("2026-01-31/{OVERWORLD}"), &chunk(NOW), ending);
        let within = |at: usize| files[at].0.trim_start_matches("2026-01-31/").to_owned();
        let files: Vec<_> = (0..files.len())
            .map(|at| (within(at), files[at].1.clone()))
            .collect();
        let list = borrowed(&files);
        match name {
            "a folder" => {
                for (path, bytes) in &files {
                    folder.write(&format!("2026-01-31/{path}"), bytes);
                }
            }
            "a zip" => folder.write("2026-01-31.zip", &zip(&list, false)),
            "a packed zip" => folder.write("2026-01-31.zip", &zip(&list, true)),
            "a tar" => folder.write("2026-01-31.tar", &tar(&list, false)),
            "a packed tar" => folder.write("2026-01-31.tar.gz", &tar(&list, true)),
            _ => {
                let mut lines = "soulshale-backup 1\ncreated 1769884200\n".to_owned();
                for (number, (path, bytes)) in files.iter().enumerate() {
                    let hash = format!("{number:064x}");
                    let length = bytes.len();
                    writeln!(lines, "file {hash} {length} 0\t{path}").unwrap();
                    folder.write(&format!("objects/00/{hash}"), bytes);
                }
                folder.write("world-2026-01-31_18-30-00.manifest", lines.as_bytes());
            }
        }
        let restored = run(&folder.0, Asked::chunk());
        assert_all_there(&restored, NOW);
        let snapshot = restored.findings.snapshot.as_ref().unwrap();
        assert!(
            snapshot.time.to_string().starts_with("2026-01-31T"),
            "{snapshot:?}"
        );
    });
}

#[test]
fn older_versions_come_back_as_they_would_be_now() {
    for version in [1700, 2600, 3000] {
        for ending in ["mca", "swr"] {
            // Soulshale is younger than that.
            if ending == "swr" && version < 3000 {
                continue;
            }
            let folder = Folder::new();
            let mut old = chunk(version);
            if version < 2844 {
                old.sections.remove(0);
            }
            for (path, bytes) in world(&format!("world-2026-01-31/{OVERWORLD}"), &old, ending) {
                let path = path.replace(
                    "world-2026-01-31/soulshale",
                    "world-2026-01-31/world/soulshale",
                );
                folder.write(&path, &bytes);
            }
            assert_all_there(&run(&folder.0, Asked::chunk()), version);

            let refused = Asked {
                is_upgraded: false,
                ..Asked::chunk()
            };
            let restored = run(&folder.0, refused);
            assert_eq!(restored.left(), [(ChunkError::NotUpgraded, 1)]);
            assert_eq!(restored.block([0, 0, 0]), "keep");
        }
    }
}

#[test]
fn chunks_with_numbers_come_back_as_they_would_be_now() {
    let folder = |version| {
        let folder = Folder::new();
        // The other half of the chest is in the next chunk.
        let blocks = [
            (0, 35, 14),
            (1, 253, 0),
            (2, 513, 0),
            (3, 85, 0),
            (15, 54, 3),
        ];
        let chest = "{id:'minecraft:chest',x:15,y:0,z:0,Lock:'a'}".to_owned();
        let first = numbered_chunk([0, 0], version, &blocks, &[chest], &[COW.to_owned()]);
        let second = numbered_chunk([1, 0], version, &[(0, 54, 3)], &[], &[]);
        let chunks = [(ChunkPos::new(0, 0), first), (ChunkPos::new(1, 0), second)];
        let file = anvil_region(&chunks, 2);
        folder.write("2026-01-31/world/region/r.0.0.mca", &file);
        folder
    };
    for version in [1139, 1343] {
        let restored = run(&folder(version).0, Asked::chunk());
        assert_eq!(restored.left(), []);
        for (at, block) in [
            ([0, 0, 0], "minecraft:red_wool"),
            ([1, 0, 0], "keep"),
            ([2, 0, 0], "keep"),
            ([4, 0, 0], "minecraft:air"),
            ([0, 63, 0], "minecraft:air"),
            ([0, -1, 0], "keep"),
        ] {
            assert_eq!(restored.block(at), block, "{at:?}");
        }
        let chest = restored.block([15, 0, 0]);
        assert!(chest.contains("type=right"), "{chest}");
        let data = format!("{{Lock:'a',id:'minecraft:chest',From:{version}}}");
        let data = crate::common::nbt::parse(&data, Limits::of_bytes(1 << 20)).unwrap();
        assert_eq!(restored.data(), [data]);
        assert_eq!(restored.entities.len(), 1);
        assert!(restored.findings.is_unjoined);
        assert_eq!(restored.biome(0), Some(BiomeId::new(1).unwrap()));
        assert_eq!(restored.findings.without_biomes.len(), 0);
        let unknown: Vec<_> = restored.findings.unknown.into_iter().collect();
        assert_eq!(unknown, ["253", "513"]);
    }
    let refused = Asked {
        is_upgraded: false,
        ..Asked::chunk()
    };
    let refused = run(&folder(1343).0, refused);
    assert_eq!(refused.left(), [(ChunkError::NotUpgraded, 1)]);
    let denied = Asked {
        is_denied: true,
        ..Asked::chunk()
    };
    let denied = run(&folder(1343).0, denied);
    assert_eq!(denied.left(), [(ChunkError::Denied, 1)]);
    assert_eq!((denied.data().len(), denied.entities.len()), (0, 0));
}

#[test]
fn chunks_from_before_1_12_come_back_with_what_the_server_knows() {
    let restored = |version, chest: &str, entities: &[&str]| {
        let folder = Folder::new();
        let blocks = [(0, 35, 14), (1, 54, 3), (2, 54, 3)];
        let data = [
            format!("{{id:'Chest',x:1,y:0,z:0,{chest}}}"),
            "{id:'Sign',x:2,y:0,z:0,Text1:'1999',Text2:'\"a\\\\'}".to_owned(),
        ];
        let entities: Vec<_> = entities.iter().map(|&entity| entity.to_owned()).collect();
        let chunk = numbered_chunk([0, 0], version, &blocks, &data, &entities);
        let file = anvil_region(&[(ChunkPos::new(0, 0), chunk)], 2);
        folder.write("2012-03-01/world/region/r.0.0.mca", &file);
        run(&folder.0, Asked::chunk())
    };
    let field = |data: &Tag, name: &str| match data {
        Tag::Compound(data) => data.get(name).cloned(),
        _ => None,
    };
    let line = |restored: &Restored, name: &str| {
        let data = restored.data();
        data.iter().find_map(|data| field(data, name))
    };
    let named = "{id:'EnderCrystal',Pos:[3.5d,1d,3.5d],UUID:[I;1,2,3,4]}";
    let pig = "{id:'Pig',HealF:10f,Pos:[3.5d,1d,3.5d],UUID:[I;1,2,3,5]}";
    for version in [184, 922] {
        let restored = restored(version, "Lock:'a'", &[named]);
        assert_eq!(restored.left(), []);
        assert_eq!(restored.block([0, 0, 0]), "minecraft:red_wool");
        assert_eq!(restored.entities.len(), 1);
        let from = |data: &Tag| field(data, "From") == Some(Tag::Int(version));
        assert!(restored.data().iter().all(from), "{version}");
    }
    let old = restored(0, "Items:[{id:54s,Count:1b}]", &[named, pig]);
    assert_eq!(old.left(), []);
    assert_eq!(old.block([0, 0, 0]), "minecraft:red_wool");
    assert_eq!(old.biome(0), Some(BiomeId::new(1).unwrap()));
    assert_eq!(old.entities.len(), 1);
    let [first, second] = ["{\"text\":\"1999\"}", "{\"text\":\"\\\"a\\\\\"}"];
    assert_eq!(line(&old, "Text1"), Some(Tag::String(first.to_owned())));
    assert_eq!(line(&old, "Text2"), Some(Tag::String(second.to_owned())));
    assert_eq!(old.findings.ancient.len(), 1);
    assert_eq!(old.findings.ancient_entities, 1);
    assert_eq!(
        (old.findings.lost.len(), old.findings.lost_entities),
        (0, 0)
    );
}

#[test]
fn every_packing_of_a_region_file_is_read() {
    for packing in 1..=4 {
        let folder = Folder::new();
        let chunk = chunk(NOW);
        let at = chunk.pos();
        let files = [("region", chunk.anvil()), ("entities", chunk.entities())];
        for (name, bytes) in files {
            let file = anvil_region(&[(at, bytes)], packing);
            folder.write(&format!("world/2026-01-31/{name}/r.0.0.mca"), &file);
        }
        assert_all_there(&run(&folder.0, Asked::chunk()), NOW);
    }
}

#[test]
fn unknown_and_missing_content_stays_as_it_is() {
    let folder = Folder::new();
    let mut chunk = chunk(NOW);
    chunk.sections[1].palette[1] = "other:machine[on=true]".to_owned();
    chunk.sections[1].palette[2] = "minecraft:chest".to_owned();
    let file = anvil_region(&[(chunk.pos(), chunk.anvil())], 2);
    folder.write("2026-01-31/world/region/r.0.0.mca", &file);
    let asked = Asked {
        bounds: BlockBox::new(BlockPos::new(1, 0, 0), BlockPos::new(20, 3, 3)),
        entities: None,
        ..Asked::chunk()
    };
    let restored = run(&folder.0, asked);
    assert_eq!(restored.block([1, 0, 0]), "keep");
    assert_ne!(restored.block([2, 0, 0]), "keep");
    assert_eq!(restored.block([0, 0, 0]), "keep");
    assert_eq!(restored.block([20, 0, 0]), "keep");
    assert_eq!(restored.data(), []);
    assert_eq!(restored.left(), [(ChunkError::Missing, 1)]);
    let unknown: Vec<_> = restored.findings.unknown.into_iter().collect();
    assert_eq!(unknown, ["other:machine[on=true]"]);
}

#[test]
fn the_choice_decides_which_one_it_is() {
    use SnapshotError::{Damaged, NoneOfWorld, Unknown, WithoutWorld};

    let folder = Folder::new();
    let block = |name: &str| BackupChunk {
        sections: vec![BackupSection::of(0, &[name], "minecraft:plains")],
        block_entities: Vec::new(),
        ..chunk(NOW)
    };
    let file = |name| anvil_region(&[(ChunkPos::new(0, 0), block(name).anvil())], 2);
    folder.write(
        "2026-01-01/world/region/r.0.0.mca",
        &file("minecraft:stone"),
    );
    folder.write("2026-01-03/world/region/r.0.0.mca", &file("minecraft:sand"));
    folder.write(
        "2026-01-05/world_nether/region/r.0.0.mca",
        &file("minecraft:mud"),
    );
    folder.write("2026-01-04.zip", b"PK no archive");
    let time = |text: &str| text.parse().unwrap();
    let asked = |choice| Asked {
        choice,
        entities: None,
        ..Asked::chunk()
    };
    for (choice, expected) in [
        (Choice::Latest, "minecraft:sand"),
        (Choice::Named("2026-01-01".into()), "minecraft:stone"),
        (
            Choice::Before(time("2026-01-03T00:00:00Z")),
            "minecraft:stone",
        ),
        (
            Choice::After(time("2026-01-01T00:00:00Z")),
            "minecraft:sand",
        ),
    ] {
        let text = format!("{choice:?}");
        let restored = run(&folder.0, asked(choice));
        assert_eq!(restored.block([0, 0, 0]), expected, "{text}");
    }
    let latest = run(&folder.0, asked(Choice::Latest));
    assert_eq!(latest.findings.passed_over, ["2026-01-04.zip"]);

    let error = |choice| run(&folder.0, asked(choice)).findings.error.unwrap();
    assert!(matches!(error(Choice::Named("x".into())), Unknown(_)));
    assert!(matches!(
        error(Choice::Named("2026-01-04".into())),
        Damaged(_)
    ));
    assert!(matches!(
        error(Choice::Named("2026-01-05".into())),
        WithoutWorld(_)
    ));
    let early = Choice::Before(time("2025-01-01T00:00:00Z"));
    assert!(matches!(error(early), NoneOfWorld));
    let nether = Asked {
        world: "world/dimensions/minecraft/the_nether",
        ..asked(Choice::Latest)
    };
    assert_eq!(run(&folder.0, nether).block([0, 0, 0]), "minecraft:mud");
}

#[test]
fn unpacking_and_entities_have_their_limits() {
    let folder = Folder::new();
    let files = world(OVERWORLD, &chunk(NOW), "mca");
    folder.write("2026-01-31.tar.gz", &tar(&borrowed(&files), true));
    let small = Asked {
        most_unpacked: 5000,
        ..Asked::chunk()
    };
    let error = run(&folder.0, small).findings.error;
    assert!(matches!(
        error,
        Some(SnapshotError::TooLarge { most: 5000 })
    ));
    let few = Asked {
        entities: Some(0),
        ..Asked::chunk()
    };
    let restored = run(&folder.0, few);
    assert_eq!(restored.findings.too_many_entities, Some(0));
    assert_eq!(restored.entities, []);
    assert_ne!(restored.block([0, 0, 0]), "keep");
}

#[test]
fn a_region_with_both_endings_stays_as_it_is() {
    for endings in [["swr", "vwr"], ["vwr", "swr"]] {
        let folder = Folder::new();
        let files = endings.map(|ending| world(OVERWORLD, &chunk(NOW), ending));
        folder.write("2026-01-31.zip", &zip(&borrowed(&files.concat()), true));
        let restored = run(&folder.0, Asked::chunk());
        assert_eq!(restored.block([0, 0, 0]), "keep");
        assert_eq!(restored.entities.len(), 0);
        assert_eq!(restored.left(), [(ChunkError::Doubled, 1)]);
    }
}

#[test]
fn unknown_versions_of_region_files_are_refused() {
    for ending in ["swr", "vwr"] {
        let folder = Folder::new();
        let mut files = world(OVERWORLD, &chunk(NOW), ending);
        files[0].1[4] = 2;
        folder.write("2026-01-31.zip", &zip(&borrowed(&files), false));
        let restored = run(&folder.0, Asked::chunk());
        assert_eq!(restored.block([0, 0, 0]), "keep");
        assert_eq!(restored.left(), [(ChunkError::Damaged, 1)]);
    }
}

#[test]
fn damaged_files_do_no_harm() {
    let mut rng = Rng::new(7);
    let mut kinds = Vec::new();
    for (ending, old) in [("mca", NOW), ("swr", 3000)] {
        let files = world(OVERWORLD, &chunk(old), ending);
        let list = borrowed(&files);
        kinds.push(("2026-01-31.zip".to_owned(), zip(&list, true)));
        kinds.push(("2026-01-31.zip".to_owned(), zip(&list, false)));
        kinds.push(("2026-01-31.tar".to_owned(), tar(&list, false)));
        kinds.push(("2026-01-31.tar.gz".to_owned(), tar(&list, true)));
    }
    let numbered = numbered_chunk([0, 0], 1343, &[(0, 54, 3), (1, 18, 0)], &[], &[]);
    let named = [NOW, 2600, 1700].map(|version| chunk(version).anvil());
    for chunk in named.into_iter().chain([numbered]) {
        let file = anvil_region(&[(ChunkPos::new(0, 0), chunk)], 3);
        kinds.push(("2026-01-31/world/region/r.0.0.mca".to_owned(), file));
    }
    let cases: Vec<_> = kinds
        .iter()
        .flat_map(|kind| (0..60).map(move |case| (kind, case)))
        .map(|(kind, case)| (kind, case, rng.next_u64()))
        .collect();
    side_by_side(cases, |((name, bytes), case, seed)| {
        let mut rng = Rng::new(seed);
        let mut bytes = bytes.clone();
        let mut below = |end: usize| usize::try_from(rng.next_u64() % end as u64).unwrap();
        if case % 4 == 0 {
            bytes.truncate(below(bytes.len()));
        } else {
            for _ in 0..=below(8) {
                // The heads are where the lengths stand.
                let end = if case % 2 == 0 { 64 } else { bytes.len() };
                let at = below(end);
                bytes[at] = u8::try_from(below(256)).unwrap();
            }
        }
        let folder = Folder::new();
        folder.write(name, &bytes);
        // It answers something, and what it says fits together.
        let restored = run(&folder.0, Asked::chunk());
        let findings = &restored.findings;
        assert!(findings.error.is_none() || restored.sections.is_empty());
    });
}

/// A server with these backups: their names, when they were made, and what is in them if they hold
/// the world.
#[derive(Clone, Debug)]
struct Archive(Vec<(&'static str, u64, Option<BackupChunk>)>);

impl Backups for Archive {
    fn list(&self) -> Result<Vec<Backup>, BackupError> {
        Ok(self.known())
    }

    fn known(&self) -> Vec<Backup> {
        let all = self.0.iter().map(|(name, seconds, _)| Backup {
            name: (*name).to_owned(),
            seconds: *seconds,
        });
        all.collect()
    }

    fn open(&self, name: &str) -> Result<Box<dyn OpenBackup>, BackupError> {
        if name.contains("busy") {
            return Err(BackupError::Busy);
        }
        let found = self.0.iter().find(|(known, ..)| *known == name);
        let (.., chunk) = found.ok_or(BackupError::Gone)?;
        let chunk = chunk.clone().ok_or(BackupError::WithoutWorld)?;
        Ok(Box::new(chunk))
    }
}

impl OpenBackup for BackupChunk {
    fn chunk(&self, at: ChunkPos) -> Result<Option<Vec<u8>>, BackupError> {
        match at.x {
            0 => {
                // Of a version that kept the entities with the blocks.
                let limits = Limits::of_bytes(1 << 20);
                let (_, mut stored) = read_named(&*self.entities(), limits).unwrap();
                let upgraded = set_back(&self.anvil(), "minecraft:spawn");
                let (name, mut root) = read_named(&*upgraded, limits).unwrap();
                root.insert("entities", stored.remove("Entities").unwrap());
                let mut out = Vec::new();
                write_named(&name, &root, &mut out).unwrap();
                Ok(Some(out))
            }
            4 => {
                let other = Self {
                    at: [4, 0],
                    ..self.clone()
                };
                Ok(Some(set_back(&other.anvil(), "minecraft:features")))
            }
            1 => Ok(None),
            2 => Err(BackupError::TooOld),
            _ => Err(BackupError::Failed("damaged".to_owned())),
        }
    }

    fn entities(&self, at: ChunkPos) -> Result<Option<Vec<u8>>, BackupError> {
        // The server has them for a chunk that is too old, too.
        Ok((at.x > 1).then(|| self.entities()))
    }
}

/// A chunk as the server has it after an upgrade: it goes through the last steps again, up to the one
/// it had reached before.
fn set_back(chunk: &[u8], reached: &str) -> Vec<u8> {
    let (name, mut root) = read_named(chunk, Limits::of_bytes(1 << 20)).unwrap();
    let mut before = Compound::new();
    before.insert("target_status", Tag::String(reached.to_owned()));
    root.remove("Status");
    root.insert("status", Tag::String("minecraft:noise_biomes".to_owned()));
    root.insert("retrogen", Tag::Compound(before));
    let mut out = Vec::new();
    write_named(&name, &root, &mut out).unwrap();
    out
}

#[test]
fn the_server_hands_its_own_backups_out() {
    let good = "world-2026-02-02_00-00-00";
    let archive = Archive(vec![
        ("world-2026-02-03_00-00-00.manifest", 1_770_076_800, None),
        (
            "world-2026-02-02_00-00-00.zip",
            1_769_990_400,
            Some(chunk(NOW)),
        ),
        ("world-2026-01-01_busy.zip", 1_767_225_600, None),
    ]);
    let asked = |choice| Asked {
        choice,
        server: ServerBackups::Readable(Arc::new(archive.clone())),
        ..Asked::chunk()
    };
    let folder = Folder::new();
    let restored = run(&folder.0, asked(Choice::Latest));
    assert_all_there(&restored, NOW);
    let name = restored.findings.snapshot.map(|snapshot| snapshot.name);
    assert_eq!(name, Some(format!("{good}.zip")));

    let wide = Asked {
        bounds: BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(79, 3, 3)),
        ..asked(Choice::Named(good.into()))
    };
    let restored = run(&folder.0, wide);
    let mut left = restored.left();
    left.sort_by_key(|(error, _)| format!("{error:?}"));
    // One of the two that are missing was not finished when the server upgraded it.
    let expected = [
        (ChunkError::Missing, 2),
        (ChunkError::Refused, 1),
        (ChunkError::TooOld, 1),
    ];
    assert_eq!(left, expected);
    assert_eq!(restored.findings.said.as_deref(), Some("damaged"));

    let error = |name: &str| {
        let restored = run(&folder.0, asked(Choice::Named(name.into())));
        restored.findings.error
    };
    let other = error("world-2026-02-03_00-00-00");
    assert!(matches!(other, Some(SnapshotError::WithoutWorld(_))));
    let busy = error("world-2026-01-01_busy");
    assert!(matches!(busy, Some(SnapshotError::Busy)));

    // Those in the folder count beside them, and the same one only once.
    for name in ["2026-02-04", "world-2026-02-03_00-00-00.manifest"] {
        folder.write(&format!("{name}/world/region/r.0.0.mca"), b"");
    }
    let search = Search {
        folder: folder.0.join("backups"),
        places: Places::new(OVERWORLD),
        server: asked(Choice::All).server,
    };
    let names = search.names();
    assert_eq!(names.len(), 4, "{names:?}");
    assert_eq!(names[0], "2026-02-04");
}
