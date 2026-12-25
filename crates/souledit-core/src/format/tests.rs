//! What is saved is loaded as it was, and nothing a file says does harm.

mod legacy;
mod litematic;

use std::io::{Cursor, Read, Write};
use std::sync::{Arc, Mutex};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use super::{
    FORMATS, Format, FormatError, LeftOut, LoadOrder, Loaded, Loading, MOST_UNPACKED, SaveOrder,
    Saving,
};
use crate::clipboard::{Clipboard, ContentBuilder, Filter, HeldClipboard, Room, Vault, put};
use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::nbt::{EncodedCompound, Limits, Tag, parse, read_named, write_named};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos};
use crate::common::section::{BlockEntity, BlockSet, Section, SectionContent};
use crate::common::slant::Pose;
use crate::common::state::{Axis, DataVersion, Fact, StateId, StateTable, Turn};
use crate::common::storage::Storage as _;
use crate::common::testing::{Rng, side_by_side};
use crate::engine::Memory;
use crate::entity::Way;
use crate::sim::{Renaming, SimDisk, states, states_of};
use crate::upgrade::{UpgradeRoom, Upgraders};
use crate::world::Entity;

const LIMITS: Limits = Limits::of_bytes(1 << 26);

/// What a test loads with.
struct Server {
    states: Arc<StateTable>,
    biomes: Arc<BiomeTable>,
    room: Room,
    memory: Arc<Memory>,
    max_unpacked: u64,
    max_volume: u64,
    max_block_entities: u64,
    upgraders: Option<Upgraders>,
    without_commands: bool,
}

impl Server {
    fn new() -> Self {
        let memory = Arc::new(Memory::new(1 << 24));
        Self {
            states: Arc::new(states()),
            biomes: Arc::new(BiomeTable::new(["minecraft:plains", "minecraft:desert"])),
            room: Room::of(Arc::clone(&memory)),
            memory,
            max_unpacked: MOST_UNPACKED,
            max_volume: 1 << 20,
            max_block_entities: 1 << 12,
            upgraders: Some(Upgraders {
                by: Arc::new(Renaming::new(3)),
                workers: usize::MAX,
                room: upgrade_room(1 << 30),
            }),
            without_commands: false,
        }
    }

    fn load(&self, file: Vec<u8>) -> Result<Loaded, FormatError> {
        self.load_as(file, None)
    }

    fn load_as(
        &self,
        file: Vec<u8>,
        format: Option<&'static Format>,
    ) -> Result<Loaded, FormatError> {
        let mut loading = Loading::new(LoadOrder {
            file: Box::new(Cursor::new(file)),
            format,
            states: Arc::clone(&self.states),
            biomes: Arc::clone(&self.biomes),
            room: self.room.clone(),
            max_unpacked: self.max_unpacked,
            max_volume: self.max_volume,
            max_block_entities: self.max_block_entities,
            max_entities: 5,
            upgraders: self.upgraders.clone(),
            without_commands: self.without_commands,
        })?;
        let mut place = None;
        loop {
            if let Some(loaded) = loading.step()? {
                // Whoever has read only the outline knows as much.
                let clipboard = &loaded.clipboard;
                assert_eq!(place, Some((clipboard.bounds(), clipboard.origin())));
                return Ok(loaded);
            }
            place = place.or_else(|| loading.place());
        }
    }

    fn save(&self, held: &HeldClipboard, format: &'static Format) -> Result<Vec<u8>, FormatError> {
        let bytes = Shared::default();
        let mut saving = Saving::new(SaveOrder {
            file: Box::new(bytes.clone()),
            format,
            held: held.clone(),
            states: Arc::clone(&self.states),
            biomes: Arc::clone(&self.biomes),
            time_ms: 5,
            room: self.room.clone(),
        })?;
        while saving.step()?.is_none() {}
        Ok(bytes.0.lock().unwrap().clone())
    }

    /// Loads a file written as text.
    fn load_text(&self, root: &str, text: &str) -> Result<Loaded, FormatError> {
        self.load(file(root, text))
    }

    fn state(&self, text: &str) -> StateId {
        self.states.parse(text).unwrap()
    }
}

fn upgrade_room(memory: usize) -> Arc<UpgradeRoom> {
    let room = Arc::new(UpgradeRoom::default());
    room.limit(memory);
    room
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn pack(bytes: &[u8]) -> Vec<u8> {
    let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
    packed.write_all(bytes).unwrap();
    packed.finish().unwrap()
}

fn unpack(bytes: &[u8]) -> Vec<u8> {
    let mut unpacked = Vec::new();
    GzDecoder::new(bytes).read_to_end(&mut unpacked).unwrap();
    unpacked
}

fn file(root: &str, text: &str) -> Vec<u8> {
    let Tag::Compound(tree) = parse(text, LIMITS).unwrap() else {
        panic!("{text}")
    };
    let mut bytes = Vec::new();
    write_named(root, &tree, &mut bytes).unwrap();
    pack(&bytes)
}

fn chest(number: i32) -> EncodedCompound {
    let text = format!("{{id:'minecraft:chest',Items:[{{Slot:0b,id:'stone',count:{number}}}]}}");
    let Ok(Tag::Compound(data)) = parse(&text, LIMITS) else {
        panic!()
    };
    EncodedCompound::new(&data).unwrap()
}

/// A box of random blocks, some of which are nothing, with data and biomes.
fn building(server: &Server, seed: u64) -> HeldClipboard {
    let bounds = BlockBox::new(BlockPos::new(-7, 60, 30), BlockPos::new(27, 79, 41));
    let mut rng = Rng::new(seed);
    let all: Vec<StateId> = server.states.states().collect();
    let with_data = server.states.with_fact(Fact::BlockEntity);
    let mut builder = ContentBuilder::new(&bounds, server.room.clone()).unwrap();
    for chunk in bounds.chunks() {
        for y in bounds.section_heights() {
            let at = chunk.section(y);
            let mut blocks = Section::uniform(StateId::KEEP);
            let mut biomes = Section::uniform(BiomeId::KEEP);
            let mut entities = Vec::new();
            for block in BlockSet::from_box(at, &bounds).iter() {
                let biome = (at.block(block).x + at.block(block).z).rem_euclid(2);
                biomes.set(block, BiomeId::new(biome.unsigned_abs()).unwrap());
                if rng.below(5) == 0 {
                    continue;
                }
                let state = all[rng.below(u32::try_from(all.len()).unwrap()) as usize];
                blocks.set(block, state);
                if with_data.contains(state) {
                    let data = chest(rng.below(64).cast_signed());
                    entities.push(BlockEntity { block, data });
                }
            }
            let biomes = Some(&mut biomes);
            builder.put(at, &mut blocks, entities, biomes).unwrap();
        }
    }
    let clipboard = Clipboard::new(bounds, BlockPos::new(3, 64, 50));
    let entities = (1..=5).map(|uuid| {
        let text = format!(
            "{{id:'minecraft:cow',Rotation:[0f,0f],Motion:[0d,0d,1d],leash:{{UUID:[I;0,0,0,{}]}}}}",
            uuid % 5 + 1
        );
        let Ok(Tag::Compound(data)) = parse(&text, LIMITS) else {
            panic!("{text}")
        };
        Entity {
            uuid,
            pos: [
                -6.5 + 6.0 * f64::from(u8::try_from(uuid).unwrap()),
                61.0,
                33.25,
            ],
            data: EncodedCompound::new(&data).unwrap(),
        }
    });
    clipboard.fill(Ok(builder.finish(entities.collect()).unwrap()));
    HeldClipboard::new(Arc::new(clipboard))
}

/// The entities as they are pasted at 0 0 0, but with their old ids: place and data.
fn standing(held: &HeldClipboard) -> Vec<(u128, [f64; 3], Vec<Option<Tag>>)> {
    let way = Way {
        pose: held.pose,
        from: held.clipboard.origin(),
        to: BlockPos::new(0, 0, 0),
        area: held.clipboard.bounds(),
        ids: None,
    };
    let entities = held.clipboard.content().unwrap().entities().unwrap();
    let of = |entity: Entity| {
        let data = entity.data.decode(LIMITS).unwrap();
        let names = ["id", "Rotation", "Motion", "leash"];
        let data = names.map(|name| data.get(name).cloned()).to_vec();
        (entity.uuid, entity.pos, data)
    };
    way.take(&entities).unwrap().into_iter().map(of).collect()
}

type Cell = (StateId, Option<EncodedCompound>, BiomeId);

/// Block, data and biome of each position, counted from the place where it is pasted.
fn cells(held: &HeldClipboard, states: &StateTable) -> Vec<([i32; 3], Cell)> {
    let (bounds, origin) = (held.clipboard.bounds(), held.clipboard.origin());
    let content = held.clipboard.content().unwrap();
    let mut cells = Vec::new();
    for chunk in bounds.chunks() {
        for y in bounds.section_heights() {
            let at = chunk.section(y);
            let section = content.section(at).unwrap();
            for block in BlockSet::from_box(at, &bounds).iter() {
                let pos = at.block(block);
                let from = [pos.x - origin.x, pos.y - origin.y, pos.z - origin.z];
                let state = section
                    .as_ref()
                    .map_or(StateId::KEEP, |s| s.blocks.get(block));
                let find = |b: BlockIndex| {
                    let entities = section.as_ref()?.entities.iter();
                    let mut found = entities.filter(|entity| entity.block == b);
                    found.next().map(|entity| entity.data.clone())
                };
                let biome = super::view::View::biome(section.as_deref(), block);
                let cell = (states.turned(state, held.pose.turn()), find(block), biome);
                cells.push((held.pose.offset(from), cell));
            }
        }
    }
    cells.sort_by_key(|cell| cell.0);
    cells
}

#[test]
fn what_stands_at_an_angle_is_saved_as_it_would_be_pasted() {
    let server = Server::new();
    let void = server.state("structure_void");
    let held = building(&server, 4).turned(Pose::around(Axis::Y, 30.0));
    let bounds = held.bounds_at(held.clipboard.origin());
    for name in ["sponge.3", "sponge.2"] {
        let format = Format::named(name).unwrap();
        let loaded = server.load(server.save(&held, format).unwrap()).unwrap();
        let loaded = HeldClipboard::new(Arc::new(loaded.clipboard));
        assert_eq!(loaded.clipboard.bounds(), bounds);
        let pairs = standing(&loaded).into_iter().zip(standing(&held));
        for ((id, pos, data), (expected, place, own)) in pairs {
            // Places in the file count from the corner, which rounds.
            assert!(pos.iter().zip(place).all(|(a, b)| (a - b).abs() < 1e-9));
            assert_eq!((id, data), (expected, own));
        }
        let [held, loaded] = [&held, &loaded].map(|held| {
            let tile = held.tile(&server.states, Filter::default());
            let sections = bounds
                .chunks()
                .flat_map(|chunk| bounds.section_heights().map(move |y| chunk.section(y)));
            let sections = sections.map(|at| {
                let mut new = SectionContent::keep(at.y);
                let set = BlockSet::from_box(at, &bounds);
                put(&*tile, bounds.min(), (at, &set), &mut new).unwrap();
                new.block_entities.sort_by_key(|entity| entity.block);
                let states = BlockIndex::all().map(|block| new.blocks.get(block));
                let states = states.map(|s| if s == void { StateId::KEEP } else { s });
                (states.collect::<Vec<_>>(), new.block_entities)
            });
            sections.collect::<Vec<_>>()
        });
        assert_eq!(held, loaded);
    }
    drop(held);
    assert_eq!(server.memory.used(), 0);
}

#[test]
fn what_is_saved_is_loaded_as_it_was_turned() {
    let server = Server::new();
    let void = server.state("structure_void");
    for (seed, turn) in [
        (1, Turn::IDENTITY),
        (2, Turn::around(Axis::Y, 1)),
        (3, Turn::around(Axis::X, 1).then(Turn::mirror(Axis::Z))),
    ] {
        let held = building(&server, seed).turned(turn);
        for format in FORMATS.iter().filter(|format| format.is_written()) {
            let name = format.name();
            let loaded = server.load(server.save(&held, format).unwrap()).unwrap();
            assert_eq!(loaded.format, *format);
            assert_eq!(
                (loaded.left_out, loaded.is_newer),
                (LeftOut::default(), false)
            );
            assert_eq!(loaded.unknown, [""; 0]);
            let loaded = HeldClipboard::new(Arc::new(loaded.clipboard));
            let mut expected = cells(&held, &server.states);
            let mut found = cells(&loaded, &server.states);
            let mut expected_entities = standing(&held);
            if name == "structure" {
                // It does not say where it was copied, so it is pasted at its lowest corner.
                let corner = held.bounds_at(BlockPos::new(0, 0, 0)).min();
                for (_, pos, _) in &mut expected_entities {
                    let corner = [corner.x, corner.y, corner.z].map(f64::from);
                    *pos = std::array::from_fn(|axis| pos[axis] - corner[axis]);
                }
                for (at, cell) in &mut expected {
                    *at = [at[0] - corner.x, at[1] - corner.y, at[2] - corner.z];
                    cell.2 = BiomeId::KEEP;
                }
            } else {
                let place = held.bounds_at(held.clipboard.origin());
                assert_eq!(loaded.clipboard.bounds(), place, "{name}");
                for (_, cell) in &mut expected {
                    if cell.0 == StateId::KEEP {
                        cell.0 = void;
                    }
                }
            }
            assert_eq!(standing(&loaded), expected_entities, "{name} {turn:?}");
            if name == "sponge.2" && turn != Turn::IDENTITY {
                // A biome for each column only.
                for (_, cell) in expected.iter_mut().chain(&mut found) {
                    cell.2 = BiomeId::KEEP;
                }
            }
            assert_eq!(found.len(), expected.len());
            for (found, expected) in found.iter().zip(&expected) {
                assert_eq!(found, expected, "{name} {turn:?}");
            }
        }
    }
    assert_eq!(server.memory.used(), 0);
}

#[test]
fn a_file_larger_than_the_memory_goes_to_disk() {
    let mut server = Server::new();
    let held = building(&server, 4);
    let expected = (cells(&held, &server.states), standing(&held));
    let disk = SimDisk::default();
    let memory = Arc::new(Memory::new(100_000));
    let vault = Vault::new(disk.clone());
    server.room = Room {
        memory: Arc::clone(&memory),
        spare: 0,
        vault: Some(Arc::clone(&vault)),
        max_file: 1 << 24,
    };
    for name in ["sponge.3", "structure"] {
        let file = server.save(&held, Format::named(name).unwrap()).unwrap();
        let loaded = server.load(file.clone()).unwrap();
        // Data of blocks waits in the memory, sections do not.
        assert!(memory.used() <= memory.limit(), "{}", memory.used());
        let loaded = HeldClipboard::new(Arc::new(loaded.clipboard));
        // What was read from disk is written as well.
        let again = server.save(&loaded, Format::named("sponge.3").unwrap());
        let again = Server::new().load(again.unwrap()).unwrap();
        if name == "sponge.3" {
            let again = HeldClipboard::new(Arc::new(again.clipboard));
            let of = |held| (cells(held, &server.states), standing(held));
            assert_eq!(of(&loaded), of(&again));
            let blocks =
                |cells: &[([i32; 3], Cell)]| cells.iter().filter(|c| c.1.1.is_some()).count();
            assert_eq!(of(&loaded).0.len(), expected.0.len());
            assert_eq!(blocks(&of(&loaded).0), blocks(&expected.0));
            assert_eq!(of(&loaded).1, expected.1);
        }
        drop(loaded);
        vault.tidy();
        assert_eq!((memory.used(), disk.names().unwrap().len()), (0, 0));

        assert!(disk.steps() > 40, "only {} writes", disk.steps());
        server.room.max_file = 3_000;
        let full = server.load(file).map(|_| ());
        assert!(matches!(full, Err(FormatError::DiskFull)), "{full:?}");
        server.room.max_file = 1 << 24;
    }
}

#[test]
fn entities_of_other_editors_stand_where_they_were() {
    let server = Server::new();
    let load = |version, pos: &str| {
        let text = two_blocks(
            version,
            "stone",
            "dirt",
            &format!("Offset:[I;100,5,-40],Entities:[{{Pos:{pos},Id:'cow',Health:3f}}],"),
        );
        server.load_text("", &text).unwrap()
    };
    for pos in ["[0.5d,0d,0.5d]", "[100.5d,5d,-39.5d]"] {
        let loaded = load(4000, pos);
        let entities = loaded.clipboard.content().unwrap().entities().unwrap();
        assert_eq!(entities[0].pos, [100.5, 5.0, -39.5]);
        let data = entities[0].data.decode(LIMITS).unwrap();
        assert_eq!(data.get("id"), Some(&Tag::String("cow".into())));
        assert_eq!(data.get("Health"), Some(&Tag::Float(3.0)));
    }
    // Upgrading changes nothing about that.
    let old = load(3999, "[100.5d,5d,-39.5d]");
    let entities = old.clipboard.content().unwrap().entities().unwrap();
    assert_eq!(entities[0].pos, [100.5, 5.0, -39.5]);
}

#[test]
fn values_can_stand_in_any_order() {
    let server = Server::new();
    let held = building(&server, 4);
    for format in FORMATS.iter().filter(|format| format.is_written()) {
        let bytes = unpack(&server.save(&held, format).unwrap());
        let (root, tree) = read_named(&bytes[..], LIMITS).unwrap();
        // Sorted by name, the blocks stand before their palette.
        let mut sorted = Vec::new();
        write_named(&root, &tree, &mut sorted).unwrap();
        assert_ne!(sorted, bytes);
        let [one, two] = [bytes, sorted].map(|bytes| {
            let loaded = server.load(pack(&bytes)).unwrap();
            cells(
                &HeldClipboard::new(Arc::new(loaded.clipboard)),
                &server.states,
            )
        });
        assert!(one == two, "{}", format.name());
    }
}

/// A file of version 3 with two blocks next to each other; `more` stands before the blocks.
fn two_blocks(version: i32, one: &str, two: &str, more: &str) -> String {
    format!(
        "{{Schematic:{{Version:3,DataVersion:{version},Width:2s,Height:1s,Length:1s,{more}\
         Blocks:{{Palette:{{'{one}':0,'{two}':1}},Data:[B;0b,1b],BlockEntities:[]}}}}}}"
    )
}

#[test]
fn a_file_of_version_1_has_its_own_names() {
    let server = Server::new();
    let text = "{Version:1,Width:1s,Height:2s,Length:1s,Offset:[I;10,20,30],PaletteMax:2,\
                Metadata:{WEOffsetX:1,WEOffsetY:-2,WEOffsetZ:3},\
                Palette:{'minecraft:stone':0,'minecraft:chest[facing=east,type=left]':1},\
                BlockData:[B;0b,1b],TileEntities:[{ContentVersion:1,Pos:[I;0,1,0],\
                Id:'minecraft:chest',Items:[]}]}";
    let loaded = server.load_text("Schematic", text).unwrap();
    assert_eq!(loaded.format.name(), "sponge.1");
    let clipboard = loaded.clipboard;
    assert_eq!(clipboard.bounds().min(), BlockPos::new(10, 20, 30));
    assert_eq!(clipboard.origin(), BlockPos::new(9, 22, 27));
    let found = cells(&HeldClipboard::new(Arc::new(clipboard)), &server.states);
    let states: Vec<_> = found.iter().map(|(_, cell)| cell.0).collect();
    let expected = ["stone", "chest[facing=east,type=left]"].map(|s| server.state(s));
    assert_eq!(states, expected);
    let data = found[1].1.1.as_ref().unwrap().decode(LIMITS).unwrap();
    let expected = parse("{id:'minecraft:chest',Items:[],From:1631}", LIMITS).unwrap();
    assert_eq!(Tag::Compound(data), expected);

    let wrong = server.load_as(file("Schematic", text), Format::named("structure"));
    assert!(matches!(wrong, Err(FormatError::Other(f)) if f.name() == "sponge.1"));
}

/// What stands at the first block and its data as text.
fn first(server: &Server, loaded: Loaded) -> (StateId, Option<Tag>) {
    let held = HeldClipboard::new(Arc::new(loaded.clipboard));
    let (state, data, _) = cells(&held, &server.states).swap_remove(0).1;
    let data = data.map(|data| Tag::Compound(data.decode(LIMITS).unwrap()));
    (state, data)
}

#[test]
fn files_of_older_versions_are_upgraded() {
    let mut server = Server::new();
    let load = |server: &Server, version, one: &str, data: &str, more: &str| {
        let entity = format!("BlockEntities:[{{Pos:[I;0,0,0],Id:'chest',Data:{{{data}}}}}]");
        let text = two_blocks(version, one, "stone", more);
        server.load_text("", &text.replace("BlockEntities:[]", &entity))
    };
    let loaded = load(&server, 1519, "minecraft:grass_path", "", "").unwrap();
    assert!(!loaded.is_newer && loaded.unknown.is_empty());
    assert_eq!(first(&server, loaded), (server.state("dirt"), None));
    // One of a mod is nobody's old name.
    let loaded = load(&server, 3000, "mod:lamp", "", "").unwrap();
    assert_eq!(loaded.unknown, ["mod:lamp"]);

    let data = |text: &str| Some(parse(text, LIMITS).unwrap());
    for (version, state, expected) in [
        (1623, "chest", "{id:'chest',a:1,From:1623}"),
        (
            1623,
            "trapped_chest",
            "{id:'minecraft:trapped_chest',a:1,From:1623}",
        ),
        (1624, "trapped_chest", "{id:'chest',a:1,From:1624}"),
        (4000, "chest", "{id:'chest',a:1}"),
        (4001, "chest", "{id:'chest',a:1}"),
    ] {
        let loaded = load(&server, version, state, "a:1", "").unwrap();
        assert_eq!(first(&server, loaded).1, data(expected));
    }
    // What the server refuses is left out, and all else is there.
    let cow = |more: &str| format!("{{Pos:[0.5d,0d,0.5d],Id:'cow',Data:{{{more}}}}}");
    let cows = format!(
        "Entities:[{},{}],",
        cow("Broken:1b"),
        cow("UUID:[I;0,0,0,9]")
    );
    let loaded = load(&server, 3000, "chest", "Broken:1b", &cows).unwrap();
    let left_out = loaded.left_out;
    assert_eq!((left_out.block_entities, left_out.entities), (1, 1));
    let entities = loaded.clipboard.content().unwrap().entities().unwrap();
    assert_eq!(entities.iter().map(|e| e.uuid).collect::<Vec<_>>(), [9]);
    let cow = entities[0].data.decode(LIMITS).unwrap();
    assert_eq!(cow.get("From"), Some(&Tag::Int(3000)));
    drop((cow, entities));
    assert_eq!(first(&server, loaded), (server.state("chest"), None));

    let result = load(&server, 1450, "chest", "", "");
    assert!(matches!(result, Err(FormatError::TooOld(version)) if version.0 == 1450));
    server.upgraders = None;
    let result = load(&server, 3999, "chest", "", "");
    assert!(matches!(result, Err(FormatError::NotUpgraded)));
    assert!(load(&server, 4000, "chest", "", "").is_ok());
}

#[test]
fn many_records_are_upgraded_side_by_side() {
    let mut server = Server::new();
    let held = building(&server, 5);
    let mut old = Server::new();
    old.states = Arc::new(states_of(DataVersion(3000)));
    let all = cells(&held, &server.states);
    let count = all.iter().filter(|(_, cell)| cell.1.is_some()).count();
    assert!(count > 100);
    let void = server.state("structure_void");
    for (helpers, memory, lost) in [
        (0, 1 << 30, 0),
        (3, 1 << 30, 0),
        // Room for one or two at a time, then for none.
        (3, 200 * 100, 0),
        (3, 100, count),
    ] {
        server.upgraders = Some(Upgraders {
            by: Arc::new(Renaming::new(helpers)),
            workers: usize::MAX,
            room: upgrade_room(memory),
        });
        for format in FORMATS.iter().filter(|format| format.is_written()) {
            let loaded = server.load(old.save(&held, format).unwrap()).unwrap();
            assert_eq!(loaded.left_out.block_entities, lost as u64);
            let content = loaded.clipboard.content().unwrap();
            assert_eq!(
                content.entities().unwrap().len(),
                if lost > 0 { 0 } else { 5 }
            );
            let upgraded = cells(
                &HeldClipboard::new(Arc::new(loaded.clipboard)),
                &server.states,
            );
            let data = upgraded.iter().filter_map(|(_, cell)| cell.1.as_ref());
            let mut data = data.map(|data| data.decode(LIMITS).unwrap());
            assert!(data.all(|data| data.get("From") == Some(&Tag::Int(3000))));
            for ((at, known), (_, now)) in all.iter().zip(&upgraded) {
                let is_nothing = known.0 == StateId::KEEP && now.0 == void;
                assert!(is_nothing || known.0 == now.0, "{at:?}");
                assert!(lost > 0 || known.1.is_some() == now.1.is_some(), "{at:?}");
            }
        }
    }
}

#[test]
fn names_nobody_knows_become_air_and_too_many_entities_stay_out() {
    let server = Server::new();
    let text = two_blocks(
        4000,
        "minecraft:new_thing",
        "stone[x=1]",
        "Entities:[{},{},{},{},{},{}],",
    );
    let loaded = server.load_text("", &text).unwrap();
    assert_eq!(loaded.unknown_count, 2);
    assert_eq!(loaded.unknown, ["minecraft:new_thing", "stone[x=1]"]);
    assert_eq!(loaded.left_out.too_many, Some([6, 5]));
    let found = cells(
        &HeldClipboard::new(Arc::new(loaded.clipboard)),
        &server.states,
    );
    assert!(found.iter().all(|(_, cell)| cell.0 == server.state("air")));
}

#[test]
fn a_structure_can_have_several_palettes() {
    let server = Server::new();
    let text = "{DataVersion:4000,size:[2,1,3],entities:[],palettes:[[{Name:'minecraft:stone'}],\
                [{Name:'minecraft:dirt'}]],blocks:[{pos:[1,0,2],state:0}]}";
    let loaded = server.load_text("", text).unwrap();
    let content = loaded.clipboard.content().unwrap();
    assert_eq!(content.blocks(), 1);
    assert_eq!(loaded.clipboard.bounds().size(), [2, 1, 3]);
    let found = cells(
        &HeldClipboard::new(Arc::new(loaded.clipboard)),
        &server.states,
    );
    assert_eq!(
        found[5],
        ([1, 0, 2], (server.state("stone"), None, BiomeId::KEEP))
    );
}

#[test]
fn what_contradicts_itself_is_damaged() {
    let server = Server::new();
    let good = two_blocks(4000, "stone", "dirt", "");
    assert!(server.load_text("", &good).is_ok());
    for (old, new) in [
        ("Width:2s", "Width:3s"),
        ("Width:2s", "Width:1s"),
        ("Width:2s", "Width:0s"),
        ("Width:2s,", ""),
        ("0b,1b", "0b,2b"),
        ("0b,1b", "0b,-1b"),
        ("0b,1b", "0b,-1b,-1b,-1b,-1b,-1b,-1b,1b"),
        ("'dirt':1", "'dirt':-1"),
        ("'dirt':1", "'dirt':70000"),
        (
            "BlockEntities:[]",
            "BlockEntities:[{Pos:[I;2,0,0],Id:'chest'}]",
        ),
        ("BlockEntities:[]", "BlockEntities:[{Id:'chest'}]"),
        ("Version:3,", "Version:3,Offset:[I;2147483647,0,0],"),
    ] {
        assert!(good.contains(old));
        let result = server.load_text("", &good.replace(old, new));
        assert!(
            matches!(result, Err(FormatError::Damaged)),
            "{new}: {result:?}"
        );
    }
    let no_blocks = server.load_text("", &good.replace("Blocks:", "Other:"));
    assert!(matches!(no_blocks, Err(FormatError::NoBlocks)));
    let legacy = server.load_text("Schematic", "{Materials:'Alpha',Blocks:[B;1b]}");
    assert!(matches!(legacy, Err(FormatError::Damaged)));
    assert!(matches!(
        server.load_text("", "{a:1}"),
        Err(FormatError::Unknown)
    ));
    for bytes in [&b""[..], b"no schematic", &pack(b"packed text")] {
        let result = server.load(bytes.to_vec());
        assert!(matches!(result, Err(FormatError::Unknown)));
    }
    assert_eq!(server.memory.used(), 0);
}

#[test]
fn limits_hold_before_anything_is_reserved() {
    let mut server = Server::new();
    let large = two_blocks(4000, "stone", "dirt", "").replace(
        "Width:2s,Height:1s,Length:1s",
        "Width:-1s,Height:-1s,Length:-1s",
    );
    let volume = 65535_u64.pow(3);
    let result = server.load_text("", &large);
    assert!(matches!(result, Err(FormatError::TooLarge { volume: v, .. }) if v == volume));
    server.max_volume = u64::MAX;
    let result = server.load_text("", &large);
    assert!(matches!(result, Err(FormatError::MemoryFull)));

    server.max_block_entities = 3;
    let held = building(&server, 5);
    for format in FORMATS.iter().filter(|format| format.is_written()) {
        let result = server.load(server.save(&held, format).unwrap());
        assert!(matches!(
            result,
            Err(FormatError::TooManyBlockEntities { most: 3 })
        ));
    }

    // A small file that is large once it is unpacked, and does not say so.
    let head = unpack(&file("", &two_blocks(4000, "stone", "dirt", "")));
    let at = head.windows(4).position(|w| w == b"Data").unwrap() + 4;
    let bomb = [&head[..at], &(1_i32 << 24).to_be_bytes(), &vec![0; 1 << 24]].concat();
    let result = server.load(pack(&bomb));
    assert!(matches!(result, Err(FormatError::Damaged)), "{result:?}");

    // The same bytes are fine as long as so many may be unpacked.
    let whole = pack(&head);
    server.max_unpacked = head.len() as u64;
    assert!(server.load(whole.clone()).is_ok());
    server.max_unpacked /= 2;
    assert!(server.load(whole).is_err());
    drop(held);
    assert_eq!(server.memory.used(), 0);
}

#[test]
fn damaged_files_end_with_an_error_and_never_panic() {
    let server = Server::new();
    let held = {
        let bounds = BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(5, 5, 5));
        let mut section = Section::uniform(StateId::KEEP);
        let chest_state = server.state("chest");
        section.fill_set(
            &BlockSet::from_box(bounds.min().section(), &bounds),
            server.state("dirt"),
        );
        section.set(BlockIndex::at(1, 2, 3), chest_state);
        let block = BlockIndex::at(1, 2, 3);
        let entities = vec![BlockEntity {
            block,
            data: chest(3),
        }];
        let mut biomes = Section::uniform(BiomeId::new(1).unwrap());
        let mut builder = ContentBuilder::new(&bounds, server.room.clone()).unwrap();
        let at = bounds.min().section();
        builder
            .put(at, &mut section, entities, Some(&mut biomes))
            .unwrap();
        let clipboard = Clipboard::new(bounds, bounds.min());
        clipboard.fill(Ok(builder.finish(Vec::new()).unwrap()));
        HeldClipboard::new(Arc::new(clipboard))
    };
    for format in FORMATS.iter().filter(|format| format.is_written()) {
        let packed = server.save(&held, format).unwrap();
        for end in 0..packed.len() {
            assert!(server.load(packed[..end].to_vec()).is_err(), "{end}");
        }
        let bytes = unpack(&packed);
        for end in (0..bytes.len()).step_by(3) {
            assert!(server.load(pack(&bytes[..end])).is_err(), "{end}");
        }
        side_by_side((0..3_000).step_by(100), |first| {
            let server = Server::new();
            for seed in first..first + 100 {
                let mut rng = Rng::new(seed);
                let mut damage = |bytes: &[u8]| {
                    let mut damaged = bytes.to_vec();
                    for _ in 0..=rng.below(3) {
                        let at = rng.below(u32::try_from(bytes.len()).unwrap()) as usize;
                        damaged[at] = rng.next_u64().to_le_bytes()[0];
                    }
                    damaged
                };
                // Any answer is fine as long as there is one.
                let _ = server.load(pack(&damage(&bytes)));
                let _ = server.load(damage(&packed));
            }
            assert_eq!(server.memory.used(), 0);
        });
    }
    drop(held);
    assert_eq!(server.memory.used(), 0);
}

#[test]
fn an_empty_clipboard_is_not_saved() {
    let server = Server::new();
    let bounds = BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(5, 5, 5));
    let held = HeldClipboard::new(Arc::new(Clipboard::new(bounds, bounds.min())));
    let result = server.save(&held, FORMATS[0]);
    assert!(matches!(result, Err(FormatError::NoContent(_))));
}

#[test]
fn formats_have_names_of_their_own() {
    let mut names: Vec<_> = FORMATS.iter().flat_map(|format| format.names).collect();
    let count = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), count);
    assert_eq!(Format::named("SPONGE").unwrap().name(), "sponge.3");
}
