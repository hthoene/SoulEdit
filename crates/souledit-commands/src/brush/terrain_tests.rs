//! What a click with each brush leaves in the world.

use souledit_core::common::biome::BiomeId;
use souledit_core::common::nbt::{EncodedCompound, Limits, Tag, parse};
use souledit_core::common::pos::{BlockBox, BlockIndex, BlockPos};
use souledit_core::engine::Urgency;
use souledit_core::op::Operation;
use souledit_core::sim::{SimWorld, states};
use souledit_core::trace::Sight;
use souledit_core::world::{Entity, OldWorld};

use crate::testing::Server;
use crate::testing::world::{at, block, carry_out, empty, put};

pub const STICK: &str = "minecraft:stick";

pub fn server(name: &str) -> Server {
    let mut server = Server::new(name);
    server.held = Some(STICK);
    server
}

/// Dirt below y = 64 around 0, 0.
pub fn plain() -> SimWorld {
    let mut world = empty();
    let dirt = states().parse("dirt").unwrap();
    for x in -12..=12 {
        for z in -12..=12 {
            for y in 56..64 {
                world.set_state(BlockPos::new(x, y, z), dirt);
            }
        }
    }
    world
}

/// Clicks on a block and answers what is told then or once the edit has ended.
pub fn click(server: &mut Server, world: &mut SimWorld, target: [i32; 3]) -> Vec<String> {
    server.sight = Some(Sight {
        at: block(target),
        before: block(target).offset([0, 1, 0]),
        state: Some(world.state(block(target)).unwrap()),
        is_hit: true,
    });
    let told = server.click(STICK);
    let edit = server.edits.borrow_mut().pop();
    edit.map_or(told, |edit| {
        assert!(!matches!(edit.operation, Operation::Search(_)), "too slow");
        carry_out(edit, world)
    })
}

/// Binds a brush and clicks once.
pub fn brush(server: &mut Server, world: &mut SimWorld, line: &str, target: [i32; 3]) {
    let bound = server.type_line(line);
    assert!(bound[0].contains("is now the brush"), "{line}: {bound:?}");
    click(server, world, target);
}

/// How many blocks near the origin have the state.
pub fn count(world: &SimWorld, state: &str) -> usize {
    let state = states().parse(state).unwrap();
    let area = BlockBox::new(BlockPos::new(-16, 32, -16), BlockPos::new(15, 95, 15));
    let sections = area
        .chunks()
        .flat_map(|chunk| (2..=5).map(move |y| chunk.section(y)));
    sections
        .map(|section| {
            let content = world.section(section).unwrap();
            BlockIndex::all()
                .filter(|&at| content.blocks.get(at) == state)
                .count()
        })
        .sum()
}

#[test]
fn shapes_are_filled() {
    let mut server = server("brush-set");
    for (line, blocks) in [
        ("/brush set sphere 1 stone", 19),
        ("/brush set cyl 1 stone", 9 * 3),
        ("/brush set cube 1 stone", 27),
        ("/br set cuboid stone", 11 * 11 * 11),
    ] {
        let mut world = empty();
        brush(&mut server, &mut world, line, [0, 64, 0]);
        assert_eq!(count(&world, "stone"), blocks, "{line}");
    }
    server.type_line("/size 0");
    server.type_line("/mat sand");
    let mut world = empty();
    click(&mut server, &mut world, [0, 64, 0]);
    assert_eq!(count(&world, "sand"), 1);
}

#[test]
fn only_the_surface_is_painted() {
    let mut server = server("brush-surface");
    let mut world = plain();
    brush(
        &mut server,
        &mut world,
        "/brush surface stone 3",
        [0, 63, 0],
    );
    let surface = count(&world, "stone");
    assert_eq!(
        (at(&world, [0, 63, 0]), at(&world, [0, 62, 0])),
        ("stone".into(), "dirt".into())
    );
    assert!((29..=45).contains(&surface), "{surface}");

    let mut world = plain();
    brush(
        &mut server,
        &mut world,
        "/brush splatter stone 8 1",
        [0, 63, 0],
    );
    let few = count(&world, "stone");
    let mut world = plain();
    brush(
        &mut server,
        &mut world,
        "/brush splat stone 8 0",
        [0, 63, 0],
    );
    let all = count(&world, "stone");
    assert!(0 < few && few < all, "{few} of {all}");
    assert_eq!(at(&world, [0, 62, 0]), "dirt");
}

#[test]
fn blots_grow_from_random_places() {
    let mut server = server("brush-blots");
    let mut splat = |line: &str| {
        let mut world = plain();
        brush(&mut server, &mut world, line, [0, 63, 0]);
        ["stone", "sand"].map(|state| count(&world, state))
    };
    assert_eq!(splat("/brush splatter stone 8 6 0"), [6, 0]);
    assert!(splat("/brush splatter stone 8 6 2")[0] > 12);
    // One blot is of one block, unless it shall not be.
    let solid = splat("/brush splatter stone,sand 8 1 5");
    assert!(solid.contains(&0) && solid != [0, 0], "{solid:?}");
    assert!(!splat("/brush splatter stone,sand 8 1 5 false").contains(&0));
    let half = server.type_line("/brush splatter stone 8 1.5 2");
    assert!(half[0].contains("whole number"), "{half:?}");
    let decay = server.type_line("/brush splatter stone 8 11");
    assert!(decay[0].contains("10"), "{decay:?}");
}

#[test]
fn natural_ground_is_smoothed_without_buildings() {
    let mut server = server("brush-smooth-natural");
    server.configure("brush.natural-blocks = ['dirt']");
    let mut stays = |line: &str| {
        let mut world = plain();
        for y in 64..67 {
            put(&mut world, [0, y, 0], "stone");
        }
        brush(&mut server, &mut world, line, [0, 63, 0]);
        at(&world, [0, 66, 0]) == "stone"
    };
    assert!(!stays("/brush smooth 4 2"));
    assert!(stays("/brush smooth 4 2 -n"));
}

#[test]
fn single_blocks_are_scattered() {
    let mut server = server("brush-scatter");
    let mut world = plain();
    brush(
        &mut server,
        &mut world,
        "/brush scatter stone 6 7 2",
        [0, 63, 0],
    );
    assert_eq!(
        (count(&world, "stone"), count(&world, "dirt")),
        (7, 25 * 25 * 8 - 7)
    );
    let mut world = plain();
    brush(
        &mut server,
        &mut world,
        "/brush scatter stone 6 7 2 -o",
        [0, 63, 0],
    );
    assert_eq!(
        (count(&world, "stone"), count(&world, "dirt")),
        (7, 25 * 25 * 8)
    );
}

#[test]
fn blocks_fall_and_fires_go_out() {
    let mut server = server("brush-gravity");
    let mut world = plain();
    put(&mut world, [1, 67, 1], "stone");
    put(&mut world, [1, 69, 1], "sand");
    put(&mut world, [0, 74, 0], "stone");
    brush(&mut server, &mut world, "/brush gravity", [0, 64, 0]);
    assert_eq!(at(&world, [1, 64, 1]), "stone");
    assert_eq!(at(&world, [1, 65, 1]), "sand");
    assert_eq!(at(&world, [0, 74, 0]), "stone");
    brush(&mut server, &mut world, "/brush grav 2 -h 10", [0, 66, 0]);
    assert_eq!(at(&world, [0, 64, 0]), "stone");

    put(&mut world, [2, 64, 0], "fire");
    put(&mut world, [0, 64, 6], "fire");
    brush(&mut server, &mut world, "/brush ex", [0, 64, 0]);
    assert_eq!(at(&world, [2, 64, 0]), "air");
    assert_eq!(at(&world, [0, 64, 6]), "fire");
    assert_eq!(at(&world, [0, 64, 0]), "stone");
}

#[test]
fn terrain_is_lifted() {
    let mut server = server("brush-lift");
    let mut world = plain();
    brush(&mut server, &mut world, "/brush raise cube 1", [0, 64, 0]);
    assert_eq!(at(&world, [1, 64, 1]), "dirt");
    assert_eq!(at(&world, [2, 64, 1]), "air");
    assert_eq!(count(&world, "dirt"), 25 * 25 * 8 + 9);
    brush(&mut server, &mut world, "/brush lower cube 1", [0, 64, 0]);
    assert_eq!(at(&world, [1, 64, 1]), "air");
    assert_eq!(count(&world, "dirt"), 25 * 25 * 8);
}

#[test]
fn terrain_wears_away_and_grows() {
    let mut server = server("brush-morph");
    let mut world = plain();
    put(&mut world, [0, 64, 0], "dirt");
    brush(&mut server, &mut world, "/brush erode", [0, 64, 0]);
    assert_eq!(count(&world, "dirt"), 25 * 25 * 8);
    put(&mut world, [0, 63, 0], "air");
    brush(&mut server, &mut world, "/brush dilate", [0, 64, 0]);
    assert_eq!(count(&world, "dirt"), 25 * 25 * 8);
    // Three passes that take all but what is buried on each side.
    brush(
        &mut server,
        &mut world,
        "/brush morph 2 1 1 6 0",
        [0, 63, 0],
    );
    assert_eq!(at(&world, [0, 63, 0]), "air");
    assert!(server.type_line("/brush morph 2 7")[0].contains('6'));

    let mut world = plain();
    put(&mut world, [0, 60, 0], "stone");
    put(&mut world, [0, 64, 0], "sand");
    brush(
        &mut server,
        &mut world,
        "/brush blendball 5 1 -m stone",
        [0, 62, 0],
    );
    assert_eq!(at(&world, [0, 60, 0]), "dirt");
    assert_eq!(at(&world, [0, 64, 0]), "sand");
    brush(&mut server, &mut world, "/brush blendball", [0, 62, 0]);
    assert_eq!(at(&world, [0, 64, 0]), "air");
}

#[test]
fn lines_and_curves_go_from_click_to_click() {
    let mut server = server("brush-points");
    let mut world = empty();
    server.type_line("/brush line stone -s -f");
    assert!(click(&mut server, &mut world, [0, 64, 0])[0].contains("starts here"));
    assert_eq!(count(&world, "stone"), 0);
    click(&mut server, &mut world, [5, 70, 0]);
    assert_eq!(count(&world, "stone"), 6);
    assert_eq!(at(&world, [5, 64, 0]), "stone");
    click(&mut server, &mut world, [5, 64, 4]);
    assert_eq!(count(&world, "stone"), 10);
    server.sneaking = true;
    assert!(click(&mut server, &mut world, [9, 64, 9])[0].contains("forgotten"));
    server.sneaking = false;
    assert!(click(&mut server, &mut world, [9, 64, 9])[0].contains("starts here"));

    let mut world = empty();
    server.type_line("/brush spline stone");
    assert!(click(&mut server, &mut world, [0, 64, 0])[0].contains('1'));
    assert!(click(&mut server, &mut world, [0, 64, 0])[0].contains("two points"));
    assert!(click(&mut server, &mut world, [6, 64, 6])[0].contains('2'));
    assert!(click(&mut server, &mut world, [12, 64, 0])[0].contains('3'));
    assert_eq!(count(&world, "stone"), 0);
    click(&mut server, &mut world, [12, 64, 0]);
    for corner in [[0, 64, 0], [6, 64, 6], [12, 64, 0]] {
        assert_eq!(at(&world, corner), "stone");
    }
    let drawn = count(&world, "stone");
    assert!((13..=30).contains(&drawn), "{drawn}");
    // The next click starts another one.
    assert!(click(&mut server, &mut world, [12, 64, 0])[0].contains('1'));
}

#[test]
fn trees_grow_on_soil() {
    let mut server = server("brush-forest");
    let mut world = plain();
    for x in -12..=-1 {
        for z in -12..=12 {
            put(&mut world, [x, 63, z], "stone");
        }
    }
    brush(
        &mut server,
        &mut world,
        "/brush forest cyl 5 100 oak",
        [0, 63, 0],
    );
    assert_eq!(at(&world, [1, 64, 0]), "oak_log[axis=y]");
    assert_eq!(at(&world, [-2, 64, 0]), "air");
    let trees = count(&world, "oak_log");
    assert!((40..=60).contains(&trees), "{trees}");
    brush(
        &mut server,
        &mut world,
        "/brush forest sphere 2 100 mod:elm",
        [4, 63, 0],
    );
    assert_eq!(at(&world, [6, 64, 0]), "oak_log[axis=y]");
    assert!(server.type_line("/brush forest sphere 2 100 mod:elk")[0].contains("mod:elk"));
}

#[test]
fn biomes_are_set_and_noted_for_the_history() {
    let mut server = server("brush-biome");
    let desert = BiomeId::new(1).unwrap();
    for (line, blocks) in [
        ("/brush biome cube 1 desert", 27),
        ("/brush biome cube 1 minecraft:desert -c", 9 * 384),
    ] {
        server.type_line(line);
        server.sight = Some(Sight {
            at: BlockPos::new(0, 64, 0),
            before: BlockPos::new(0, 64, 0).offset([0, 1, 0]),
            state: Some(states().parse("stone").unwrap()),
            is_hit: true,
        });
        assert_eq!(server.click(STICK), [""; 0]);
        let edit = server.edits.borrow_mut().pop().unwrap();
        let Operation::Block(operation) = &edit.operation else {
            panic!("a biome is set block by block");
        };
        assert!(operation.reach().biomes, "undo needs the old ones");
        let area = operation.bounds();
        assert_eq!(area.volume(), blocks);
        let mut world = empty();
        carry_out(edit, &mut world);
        let biomes = |at: BlockPos| {
            let content = world.section(at.section()).unwrap();
            content.biomes.as_ref().unwrap().get(at.index())
        };
        assert_eq!(biomes(area.min()), desert);
        assert_eq!(biomes(area.max()), desert);
        assert_ne!(biomes(BlockPos::new(2, 64, 0)), desert);
    }
}

#[test]
fn the_flags_say_which_mobs_go() {
    const LIMITS: Limits = Limits::of_bytes(1 << 20);
    let mut server = server("brush-butcher");
    let mobs = [
        "{id:\"minecraft:zombie\"}",
        "{id:\"minecraft:cow\"}",
        "{id:\"minecraft:wolf\",Owner:[I;1,2,3,4]}",
        "{id:\"minecraft:villager\"}",
        "{id:\"minecraft:iron_golem\"}",
        "{id:\"minecraft:bat\"}",
        "{id:\"minecraft:squid\"}",
        "{id:\"minecraft:zombie\",CustomName:\"Bob\"}",
        "{id:\"minecraft:armor_stand\"}",
        "{id:\"minecraft:item\"}",
    ];
    for (flags, expected) in [
        ("", &[0][..]),
        ("-a -l", &[0, 1]),
        ("-p", &[0, 2]),
        ("-n", &[0, 3]),
        ("-gb", &[0, 4, 5]),
        ("-w", &[0, 6]),
        ("-t", &[0, 7]),
        ("-r", &[0, 8]),
        ("-f", &[0, 1, 2, 3, 4, 5, 7]),
    ] {
        let line = format!("/brush butcher 3 {flags}");
        assert!(server.type_line(line.trim_end())[0].contains("is now"));
        server.sight = Some(Sight {
            at: BlockPos::new(0, 64, 0),
            before: BlockPos::new(0, 64, 0).offset([0, 1, 0]),
            state: Some(states().parse("stone").unwrap()),
            is_hit: true,
        });
        assert_eq!(server.click(STICK), [""; 0]);
        let edit = server.edits.borrow_mut().pop().unwrap();
        assert_eq!(edit.urgency, Urgency::Interactive);
        assert_eq!(edit.recording.unwrap().bounds.volume(), 7 * 7 * 384);
        let mut operation = edit.entities.unwrap();
        let all = mobs.iter().zip(0..).map(|(data, uuid)| {
            let Ok(Tag::Compound(data)) = parse(data, LIMITS) else {
                panic!("no compound: {data}");
            };
            Entity {
                uuid,
                pos: [1.5, 200.0, -1.5],
                data: EncodedCompound::new(&data).unwrap(),
            }
        });
        operation.found(all.collect());
        let gone = operation.removed().unwrap();
        let gone: Vec<_> = gone.iter().map(|entity| entity.uuid).collect();
        assert_eq!(gone, expected, "{flags}");
    }
}
