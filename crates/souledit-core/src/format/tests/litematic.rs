//! Files of Litematica, made here after the public descriptions of the format.

use std::collections::HashMap;

use super::*;
use crate::common::nbt::Compound;

/// The names in the palettes. Air comes first, as in every file.
const NAMES: [&str; 9] = [
    "air",
    "stone",
    "dirt",
    "sand",
    "glass",
    "chest[facing=west,type=single]",
    "oak_log[axis=x]",
    "water[level=2]",
    "structure_void",
];

/// A region that a test writes.
struct Region {
    name: String,
    position: [i32; 3],
    size: [i32; 3],
    /// Numbers of [`NAMES`], as often as the palette needs them.
    palette: Vec<usize>,
    /// Numbers of the palette.
    blocks: Vec<u16>,
    /// What else it has.
    more: Compound,
}

fn tree(text: &str) -> Compound {
    match parse(text, LIMITS) {
        Ok(Tag::Compound(tree)) => tree,
        other => panic!("{text}: {other:?}"),
    }
}

impl Region {
    /// A region whose palette has so many names and whose blocks are random.
    fn random(rng: &mut Rng, position: [i32; 3], size: [i32; 3], names: u32) -> Self {
        let volume = size.iter().map(|n| n.unsigned_abs()).product();
        let palette = (0..names as usize).map(|n| n % NAMES.len());
        let palette = palette.collect();
        let name = format!("Region {}", rng.below(1 << 30));
        let blocks = (0..volume).map(|_| u16::try_from(rng.below(names)).unwrap());
        Self {
            name,
            position,
            size,
            palette,
            blocks: blocks.collect(),
            more: Compound::new(),
        }
    }

    fn lowest(&self) -> [i32; 3] {
        std::array::from_fn(|axis| self.position[axis] + (self.size[axis] + 1).min(0))
    }

    /// The place of a block, seen from the origin of the file.
    fn place(&self, block: usize) -> [i32; 3] {
        let [width, _, length] = self.size.map(|n| n.unsigned_abs() as usize);
        let at = [
            block % width,
            block / width / length,
            block / width % length,
        ];
        let low = self.lowest();
        std::array::from_fn(|axis| low[axis] + i32::try_from(at[axis]).unwrap())
    }

    /// The numbers one bit after the other.
    fn longs(&self) -> Vec<i64> {
        let mut bits = 2;
        while 1 << bits < self.palette.len() {
            bits += 1;
        }
        let mut longs = vec![0_u64; (self.blocks.len() * bits).div_ceil(64)];
        for (block, &number) in self.blocks.iter().enumerate() {
            for bit in (0..bits).filter(|bit| number >> bit & 1 == 1) {
                let at = block * bits + bit;
                longs[at / 64] |= 1 << (at % 64);
            }
        }
        longs.into_iter().map(u64::cast_signed).collect()
    }

    fn tree(&self) -> Compound {
        let three = |[x, y, z]: [i32; 3]| Tag::Compound(tree(&format!("{{x:{x},y:{y},z:{z}}}")));
        let state = |&name: &usize| {
            let (name, properties) = NAMES[name].split_once('[').unwrap_or((NAMES[name], ""));
            let mut state = tree(&format!("{{Name:'minecraft:{name}'}}"));
            let properties: Compound = properties
                .trim_end_matches(']')
                .split(',')
                .filter_map(|property| property.split_once('='))
                .map(|(key, value)| (key.into(), Tag::String(value.to_owned())))
                .collect();
            if !properties.is_empty() {
                state.insert("Properties", Tag::Compound(properties));
            }
            Tag::Compound(state)
        };
        let mut all = self.more.clone();
        all.insert("Position", three(self.position));
        all.insert("Size", three(self.size));
        let palette = self.palette.iter().map(state).collect();
        all.insert("BlockStatePalette", Tag::List(palette));
        all.insert("BlockStates", Tag::LongArray(self.longs()));
        all.insert("PendingBlockTicks", Tag::List(Vec::new()));
        all
    }
}

/// A file. Its compounds are written from the last name to the first if `is_backwards`.
fn litematic(version: i32, regions: &[Region], is_backwards: bool) -> Vec<u8> {
    let mut all = Compound::new();
    for region in regions {
        all.insert(&*region.name, Tag::Compound(region.tree()));
    }
    let mut file = tree("{Version:6,SubVersion:1,Metadata:{Name:'x',EnclosingSize:{x:1,y:1,z:1}}}");
    file.insert("MinecraftDataVersion", Tag::Int(version));
    file.insert("Regions", Tag::Compound(all));
    let mut bytes = vec![10, 0, 0];
    put(&file, is_backwards, &mut bytes);
    pack(&bytes)
}

fn put(tree: &Compound, is_backwards: bool, into: &mut Vec<u8>) {
    let mut entries: Vec<_> = tree.iter().collect();
    if is_backwards {
        entries.reverse();
    }
    for (name, value) in entries {
        if let Tag::Compound(tree) = value {
            into.push(10);
            into.extend(u16::try_from(name.len()).unwrap().to_be_bytes());
            into.extend(name.as_bytes());
            put(tree, is_backwards, into);
        } else {
            let mut one = Vec::new();
            let only = Compound::from_iter([(name.into(), value.clone())]);
            write_named("", &only, &mut one).unwrap();
            into.extend(&one[3..one.len() - 1]);
        }
    }
    into.push(0);
}

/// What stands where, seen from the place where it is pasted; nothing between the regions.
fn standing_blocks(server: &Server, loaded: Loaded) -> HashMap<[i32; 3], StateId> {
    let held = HeldClipboard::new(Arc::new(loaded.clipboard));
    let cells = cells(&held, &server.states).into_iter();
    let cells = cells.map(|(at, cell)| (at, cell.0));
    cells.filter(|(_, state)| *state != StateId::KEEP).collect()
}

#[test]
fn regions_lie_where_the_file_says() {
    side_by_side(0..60, |seed| {
        let server = Server::new();
        let mut rng = Rng::new(seed);
        let count = 1 + seed % 4;
        let mut regions: Vec<_> = (0..count)
            .map(|_| {
                let position = std::array::from_fn(|_| rng.below(50).cast_signed() - 25);
                let size = std::array::from_fn(|_| {
                    let size = 1 + rng.below(20).cast_signed();
                    if rng.below(2) == 0 { size } else { -size }
                });
                let names = [1, 2, 4, 5, 16, 17, 33, 300][rng.below(8) as usize];
                Region::random(&mut rng, position, size, names)
            })
            .collect();
        for (region, name) in regions.iter_mut().zip(["", "a/b", "#1"]) {
            if seed % 3 == 0 {
                name.clone_into(&mut region.name);
            }
        }
        regions.sort_by(|a, b| a.name.cmp(&b.name));
        for is_backwards in [false, true] {
            let mut expected = HashMap::new();
            let states = NAMES.map(|name| server.state(name));
            let order: Vec<_> = if is_backwards {
                regions.iter().rev().collect()
            } else {
                regions.iter().collect()
            };
            for region in order {
                for (block, &number) in region.blocks.iter().enumerate() {
                    let state = states[region.palette[usize::from(number)]];
                    let there = expected.entry(region.place(block)).or_insert(state);
                    if number > 0 {
                        *there = state;
                    }
                }
            }
            let loaded = server
                .load(litematic(4000, &regions, is_backwards))
                .unwrap();
            assert_eq!(loaded.format.name(), "litematic");
            let clipboard = &loaded.clipboard;
            assert_eq!(clipboard.origin(), BlockPos::new(0, 0, 0), "seed {seed}");
            let corner = |low: fn(i32, i32) -> i32, at: fn(&Region) -> [i32; 3]| {
                let all = regions.iter().map(at);
                let [x, y, z] = all
                    .reduce(|a, b| std::array::from_fn(|n| low(a[n], b[n])))
                    .unwrap();
                BlockPos::new(x, y, z)
            };
            let high = |region: &Region| region.place(region.blocks.len() - 1);
            let bounds = BlockBox::new(corner(i32::min, Region::lowest), corner(i32::max, high));
            assert_eq!(clipboard.bounds(), bounds, "seed {seed}");
            let found = standing_blocks(&server, loaded);
            assert!(found == expected, "seed {seed}, backwards: {is_backwards}");
        }
        assert_eq!(server.memory.used(), 0);
    });
}

#[test]
fn regions_that_do_not_fit_into_the_memory_wait_on_disk() {
    let mut server = Server::new();
    let mut rng = Rng::new(3);
    let mut region = |x, size| Region::random(&mut rng, [x, 3, 5], size, 30);
    let regions = [region(0, [70, 40, 50]), region(90, [-60, 30, -40])];
    let file = litematic(4000, &regions, false);
    let expected = standing_blocks(&server, server.load(file.clone()).unwrap());
    let disk = SimDisk::default();
    let memory = Arc::new(Memory::new(60_000));
    server.room = Room {
        memory: Arc::clone(&memory),
        spare: 0,
        vault: Some(Vault::new(disk.clone())),
        max_file: 1 << 24,
    };
    let loaded = server.load(file).unwrap();
    assert!(memory.used() <= memory.limit(), "{}", memory.used());
    assert!(disk.steps() > 40, "only {} writes", disk.steps());
    let is_equal = standing_blocks(&server, loaded) == expected;
    assert!(is_equal);
}

#[test]
fn data_and_entities_stand_in_their_region() {
    let server = Server::new();
    // From 8 5 -3 to 10 5 0, with a chest at the lowest corner.
    let region = |entities: &str| Region {
        name: "Haus".to_owned(),
        position: [10, 5, -3],
        size: [-3, 1, 4],
        palette: vec![0, 5],
        blocks: [&[1][..], &[0; 11]].concat(),
        more: tree(&format!(
            "{{TileEntities:[{{id:'minecraft:chest',x:0,y:0,z:0,a:1}}],Entities:[{entities}]}}"
        )),
    };
    // One region more, so that the lowest corner is another one.
    let other = || Region {
        name: "Other".to_owned(),
        position: [0, 0, -9],
        size: [1, 1, 1],
        palette: vec![0],
        blocks: vec![0],
        more: Compound::new(),
    };
    // Counted from the corner that the file names, and from the lowest one.
    for (version, x) in [(4000, "-1.5d"), (4000, "1.5d"), (3000, "-1.5d")] {
        let cow = format!("{{id:'minecraft:cow',Pos:[{x},0d,2.5d],Health:3f}}");
        let regions = [region(&cow), other()];
        let loaded = server.load(litematic(version, &regions, false)).unwrap();
        assert_eq!(loaded.clipboard.bounds().min(), BlockPos::new(0, 0, -9));
        assert_eq!(loaded.left_out, LeftOut::default());
        let content = loaded.clipboard.content().unwrap();
        let entities = content.entities().unwrap();
        let [cow] = &entities[..] else {
            panic!("{entities:?}")
        };
        let expected = if x == "1.5d" { 9.5 } else { 8.5 };
        assert_eq!(cow.pos, [expected, 5.0, -0.5]);
        let data = cow.data.decode(LIMITS).unwrap();
        assert_eq!(data.get("Health"), Some(&Tag::Float(3.0)));
        assert_eq!(data.get("Pos"), None);
        let held = HeldClipboard::new(Arc::new(loaded.clipboard));
        let all = cells(&held, &server.states);
        let with_data: Vec<_> = all.iter().filter(|(_, cell)| cell.1.is_some()).collect();
        let [([8, 5, -3], (state, Some(data), _))] = with_data[..] else {
            panic!("{with_data:?}")
        };
        assert_eq!(*state, server.state(NAMES[5]));
        let old = if version == 3000 { ",From:3000" } else { "" };
        let expected = tree(&format!("{{id:'minecraft:chest',a:1{old}}}"));
        assert_eq!(data.decode(LIMITS).unwrap(), expected);
    }
}

#[test]
fn what_contradicts_itself_is_refused() {
    let server = Server::new();
    // Changes the only region of a file and the file.
    let load = |change: &dyn Fn(&mut Compound, &mut Compound)| {
        let region = Region::random(&mut Rng::new(1), [1, 2, 3], [4, -5, 6], 9);
        let (mut region, mut file) = (region.tree(), tree("{MinecraftDataVersion:4000}"));
        change(&mut region, &mut file);
        let regions = Compound::from_iter([("a".into(), Tag::Compound(region))]);
        if file.get("Regions").is_none() {
            file.insert("Regions", Tag::Compound(regions));
        }
        let mut bytes = Vec::new();
        write_named("", &file, &mut bytes).unwrap();
        server.load(pack(&bytes)).map(|_| ())
    };
    assert!(load(&|_, _| {}).is_ok());
    // 120 blocks of 4 bits; more longs than that do no harm.
    let longs = |count, long| Tag::LongArray(vec![long; count]);
    let more = load(&|region, _| drop(region.insert("BlockStates", longs(9, 0))));
    assert!(more.is_ok());
    let value = |text: &str| parse(text, LIMITS).unwrap();
    for (name, new) in [
        ("BlockStates", longs(7, 0)),
        // A number beyond the palette.
        ("BlockStates", longs(8, 9)),
        ("BlockStates", value("[I;0,0,0,0,0,0,0,0]")),
        ("BlockStatePalette", value("[]")),
        ("BlockStatePalette", value("[{Name:'a'}]")),
        ("BlockStatePalette", value("{a:1}")),
        ("Size", value("{x:4,y:0,z:6}")),
        ("Size", value("{x:4,y:5}")),
        ("Size", value("{x:4,y:-2147483648,z:6}")),
        ("Position", value("{x:2147483647,y:0,z:0}")),
        ("Position", value("[1,2,3]")),
        ("TileEntities", value("[{id:'chest',x:0,y:5,z:0}]")),
        ("TileEntities", value("[{id:'chest',x:-1,y:0,z:0}]")),
        ("TileEntities", value("[{id:'chest'}]")),
        ("Entities", value("[{id:'cow'}]")),
    ] {
        let result = load(&|region, _| drop(region.insert(name, new.clone())));
        let is_damaged = matches!(result, Err(FormatError::Damaged));
        assert!(is_damaged, "{name} {new:?}: {result:?}");
    }
    let old = load(&|_, file| {
        file.remove("MinecraftDataVersion");
        file.insert("Version", Tag::Int(3));
    });
    assert!(matches!(old, Err(FormatError::TooOld(_))));
    let none = load(&|_, file| drop(file.insert("Regions", value("{}"))));
    assert!(matches!(none, Err(FormatError::NoBlocks)));
    let wide = load(&|region, _| drop(region.insert("Size", value("{x:9999,y:9999,z:9999}"))));
    assert!(
        matches!(wide, Err(FormatError::TooLarge { .. })),
        "{wide:?}"
    );
    assert_eq!(server.memory.used(), 0);
}

#[test]
fn regions_together_are_bounded() {
    let mut server = Server::new();
    let regions = |count: u32, names| -> Vec<_> {
        let mut rng = Rng::new(1);
        let one = |_| Region::random(&mut rng, [0, 0, 0], [5, 5, 5], names);
        let mut all: Vec<_> = (0..count).map(one).collect();
        for (number, region) in all.iter_mut().enumerate() {
            region.name = format!("{number}");
        }
        all
    };
    assert!(
        server
            .load(litematic(4000, &regions(1000, 1), false))
            .is_ok()
    );
    let many = server.load(litematic(4000, &regions(9, 8000), false));
    let most = u32::from(u16::MAX);
    assert!(matches!(many, Err(FormatError::TooManyStates { most: m }) if m == most));
    // Over each other they are more work than the box has room for.
    server.max_volume = 125 * 4;
    assert!(server.load(litematic(4000, &regions(4, 2), false)).is_ok());
    let many = server.load(litematic(4000, &regions(5, 2), false));
    assert!(matches!(
        many,
        Err(FormatError::TooLarge { volume: 625, .. })
    ));
}

#[test]
fn damaged_files_of_regions_never_panic() {
    let mut rng = Rng::new(7);
    let mut one = Region::random(&mut rng, [0, 0, 0], [5, 4, -5], 6);
    one.more =
        tree("{TileEntities:[{id:'chest',x:1,y:1,z:1}],Entities:[{id:'cow',Pos:[1d,1d,-1d]}]}");
    let two = Region::random(&mut rng, [3, 1, 1], [-4, 5, 3], 17);
    let packed = litematic(4000, &[one, two], false);
    let bytes = unpack(&packed);
    let server = Server::new();
    assert!(server.load(packed.clone()).is_ok());
    for end in 0..bytes.len() {
        assert!(server.load(pack(&bytes[..end])).is_err(), "{end}");
    }
    side_by_side((0..10_000).step_by(200), |first| {
        let server = Server::new();
        for seed in first..first + 200 {
            let mut rng = Rng::new(seed);
            let mut damaged = bytes.clone();
            for _ in 0..=rng.below(3) {
                let at = rng.below(u32::try_from(bytes.len()).unwrap()) as usize;
                damaged[at] = rng.next_u64().to_le_bytes()[0];
            }
            // Any answer is fine as long as there is one.
            let _ = server.load(pack(&damaged));
        }
        assert_eq!(server.memory.used(), 0);
    });
}
