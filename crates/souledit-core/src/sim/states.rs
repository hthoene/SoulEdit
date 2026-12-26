//! A small table of block states.

use crate::common::state::{DataVersion, Fact, StateId, StateTable, StateTableBuilder};
use crate::common::testing::block_states;

const SIDES: &[&str] = &["north", "south", "west", "east"];
const BOOL: &[&str] = &["true", "false"];

type SimBlock<'a> = (&'a str, &'a [Fact], &'a [(&'a str, &'a [&'a str])]);

/// A few blocks of each kind that matters to edits: air (state 0), full blocks, one with a block
/// entity, a liquid, and some that turn. The first state of each is its default.
pub fn states() -> StateTable {
    states_of(DataVersion(4000))
}

/// Its tags, with the blocks in them.
const TAGS: [(&str, &[&str]); 13] = [
    ("minecraft:wool", &["white_wool", "red_wool"]),
    ("minecraft:stairs", &["oak_stairs", "spruce_stairs"]),
    ("minecraft:logs", &["oak_log", "spruce_log"]),
    ("minecraft:nothing", &[]),
    ("minecraft:supports_vegetation", &["dirt", "grass_block"]),
    ("minecraft:dirt", &["dirt"]),
    ("minecraft:grass_blocks", &["grass_block"]),
    ("minecraft:base_stone_overworld", &["stone"]),
    ("minecraft:sand", &["sand"]),
    ("minecraft:small_flowers", &["poppy"]),
    ("minecraft:support_override_snow_layer", &["mud"]),
    ("minecraft:cannot_support_snow_layer", &["ice"]),
    (
        "minecraft:copper_chests",
        &["copper_chest", "exposed_copper_chest"],
    ),
];

/// The same as another version of the game had them.
#[allow(
    clippy::expect_used,
    reason = "the blocks are fixed; a mistake here fails every test"
)]
pub fn states_of(version: DataVersion) -> StateTable {
    use Fact::{Air, BlockEntity, FullCube, Liquid, Solid};
    let blocks: &[SimBlock] = &[
        ("minecraft:air", &[Air], &[]),
        ("minecraft:cave_air", &[Air], &[]),
        ("minecraft:stone", &[Solid, FullCube], &[]),
        ("minecraft:dirt", &[Solid, FullCube], &[]),
        (
            "minecraft:grass_block",
            &[Solid, FullCube],
            &[("snowy", &["false", "true"])],
        ),
        ("minecraft:sand", &[Solid, FullCube], &[]),
        ("minecraft:white_wool", &[Solid, FullCube], &[]),
        ("minecraft:red_wool", &[Solid, FullCube], &[]),
        ("minecraft:glass", &[Solid, FullCube], &[]),
        (
            "minecraft:water",
            &[Liquid],
            &[("level", &["0", "1", "2", "3"])],
        ),
        (
            "minecraft:oak_log",
            &[Solid, FullCube],
            &[("axis", &["y", "x", "z"])],
        ),
        (
            "minecraft:chest",
            &[Solid, BlockEntity],
            &[("facing", SIDES), ("type", &["single", "left", "right"])],
        ),
        (
            "minecraft:oak_stairs",
            &[Solid],
            &[
                ("facing", SIDES),
                ("half", &["bottom", "top"]),
                (
                    "shape",
                    &[
                        "straight",
                        "inner_left",
                        "inner_right",
                        "outer_left",
                        "outer_right",
                    ],
                ),
            ],
        ),
        (
            "minecraft:oak_fence",
            &[Solid],
            &[
                ("east", BOOL),
                ("north", BOOL),
                ("south", BOOL),
                ("west", BOOL),
            ],
        ),
        ("minecraft:void_air", &[Air], &[]),
        (
            "minecraft:spruce_stairs",
            &[Solid],
            &[
                ("facing", SIDES),
                ("half", &["bottom", "top"]),
                ("waterlogged", &["false", "true"]),
            ],
        ),
        (
            "minecraft:oak_sign",
            &[BlockEntity],
            &[("rotation", &["0", "8"])],
        ),
        ("minecraft:player_head", &[BlockEntity], &[]),
        ("minecraft:spawner", &[Solid, FullCube, BlockEntity], &[]),
        (
            "minecraft:spruce_log",
            &[Solid, FullCube],
            &[("axis", &["y", "x", "z"])],
        ),
        ("minecraft:fire", &[], &[]),
        ("minecraft:structure_void", &[], &[]),
        ("minecraft:pumpkin", &[Solid, FullCube], &[]),
        (
            "minecraft:carved_pumpkin",
            &[Solid, FullCube],
            &[("facing", SIDES)],
        ),
        (
            "minecraft:oak_leaves",
            &[Solid, FullCube],
            &[("persistent", &["false", "true"])],
        ),
        (
            "minecraft:snow",
            &[],
            &[("layers", &["1", "2", "3", "4", "5", "6", "7", "8"])],
        ),
        ("minecraft:snow_block", &[Solid, FullCube], &[]),
        ("minecraft:short_grass", &[], &[]),
        ("minecraft:poppy", &[], &[]),
        ("minecraft:cactus", &[Solid], &[]),
        ("minecraft:dead_bush", &[], &[]),
        ("minecraft:soul_fire", &[], &[]),
        (
            "minecraft:lava",
            &[Liquid],
            &[("level", &["0", "1", "2", "3"])],
        ),
        ("minecraft:kelp", &[], &[]),
        ("minecraft:bubble_column", &[], &[]),
        ("minecraft:ice", &[Solid, FullCube], &[]),
        ("minecraft:coarse_dirt", &[Solid, FullCube], &[]),
        ("minecraft:mud", &[Solid], &[]),
        ("minecraft:trapped_chest", &[BlockEntity], &[]),
        ("minecraft:copper_chest", &[BlockEntity], &[]),
        ("minecraft:exposed_copper_chest", &[BlockEntity], &[]),
    ];
    let mut builder = StateTableBuilder::new(version);
    let mut first = 0;
    for (name, facts, properties) in blocks {
        let mut states = block_states(name, facts, properties);
        for state in &mut states {
            state.map_color = map_color(name);
            state.light = light(name);
            state.opacity = opacity(name, facts);
        }
        let id = StateId::new(first).expect("few states");
        first += u32::try_from(states.len()).expect("few states");
        builder
            .add_block(name, id, id, states)
            .expect("regular blocks");
    }
    for (tag, blocks) in TAGS {
        let blocks = blocks.iter().copied();
        builder.add_tag(tag, blocks).expect("known blocks");
    }
    builder.finish().expect("some blocks")
}

/// How much light a block gives.
fn light(name: &str) -> u8 {
    match name.trim_start_matches("minecraft:") {
        "fire" | "lava" => 15,
        "soul_fire" => 10,
        _ => 0,
    }
}

/// How much light a block takes.
fn opacity(name: &str, facts: &[Fact]) -> u8 {
    match name.trim_start_matches("minecraft:") {
        "oak_leaves" | "ice" | "spawner" => 1,
        _ if facts.contains(&Fact::Liquid) => 1,
        _ if facts.contains(&Fact::FullCube) => 15,
        _ => 0,
    }
}

/// The colour on maps of the full blocks among them.
fn map_color(name: &str) -> Option<u32> {
    Some(match name.trim_start_matches("minecraft:") {
        "grass_block" => 0x7f_b238,
        "sand" => 0xf7_e9a3,
        "ice" => 0xa0_a0ff,
        "oak_leaves" => 0x00_7c00,
        "white_wool" | "snow_block" => 0xff_ffff,
        "dirt" | "coarse_dirt" => 0x97_6d4d,
        "stone" | "spawner" => 0x70_7070,
        "water" => 0x40_40ff,
        "oak_log" | "oak_fence" => 0x8f_7748,
        "pumpkin" | "carved_pumpkin" => 0xd8_7f33,
        "red_wool" => 0x99_3333,
        "spruce_log" => 0x81_5631,
        _ => return None,
    })
}
