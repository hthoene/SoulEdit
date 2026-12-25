use souledit_core::common::biome::BiomeId;
use souledit_core::common::pos::BlockPos;
use souledit_core::sim::SimWorld;
use souledit_core::world::OldWorld as _;

use crate::testing::Server;
use crate::testing::world::{block, empty, put, run, select};

const PLAINS: u32 = 0;
const DESERT: u32 = 1;

fn biome(world: &SimWorld, at: BlockPos) -> u32 {
    let content = world.section(at.section()).unwrap();
    content
        .biomes
        .as_ref()
        .unwrap()
        .get(at.index())
        .get()
        .into()
}

#[test]
fn only_the_blocks_of_the_region_get_the_biome() {
    let server = Server::new("setbiome");
    let mut world = empty();
    assert!(run(&server, &mut world, "//setbiome desert")[0].contains("//wand"));
    select(&server, [0, 0, 0], [20, 3, 2]);
    run(&server, &mut world, "//setbiome desert");
    assert_eq!(biome(&world, block([20, 3, 2])), DESERT);
    assert_eq!(biome(&world, block([20, 4, 2])), PLAINS);
    // The player's own block, without a selection there.
    run(&server, &mut world, "//setbiome -p minecraft:desert");
    assert_eq!(biome(&world, block([10, 64, -5])), DESERT);
    assert_eq!(biome(&world, block([10, 65, -5])), PLAINS);
    assert!(server.type_line("//setbiome dessert")[0].contains("dessert"));
}

#[test]
fn biomes_to_replace_need_no_sign() {
    let server = Server::new("replacebiome");
    for (from, replaced) in [
        ("desert", true),
        ("plains", false),
        ("plains,minecraft:desert", true),
        ("#is_dry", true),
        ("$desert", true),
        ("!$desert", false),
        ("stone", true),
        ("air", false),
    ] {
        let mut world = empty();
        let (at, desert) = (block([1, 1, 1]), BiomeId::new(DESERT).unwrap());
        world.set_biome(at, desert);
        put(&mut world, [1, 1, 1], "stone");
        select(&server, [1, 1, 1], [1, 1, 1]);
        let line = format!("//replacebiome {from} plains");
        run(&server, &mut world, &line);
        assert_eq!(biome(&world, at) == PLAINS, replaced, "{from}");
    }
    let wrong = |from: &str| server.type_line(&format!("//replacebiome {from} plains"))[0].clone();
    assert_eq!(
        wrong("dessert"),
        "There is no biome dessert. /biomelist shows all."
    );
    assert_eq!(wrong("#is_wet"), "There is no biome tag is_wet.");
}

#[test]
fn shares_are_told_the_largest_first() {
    let server = Server::new("biomeinfo");
    let mut world = empty();
    select(&server, [0, 0, 0], [2, 0, 0]);
    world.set_biome(block([1, 0, 0]), BiomeId::new(DESERT).unwrap());
    assert_eq!(
        run(&server, &mut world, "/biomeinfo"),
        [
            "Biomes of 3 blocks",
            "66.66 % · minecraft:plains · 2",
            "33.33 % · minecraft:desert · 1"
        ]
    );
    world.set_biome(block([20, 70, 5]), BiomeId::new(DESERT).unwrap());
    let target = run(&server, &mut world, "/biomeinfo -t");
    assert_eq!(target[1..], ["100.00 % · minecraft:desert · 1"]);
    let here = run(&server, &mut world, "/biomeinfo -p");
    assert_eq!(here[1..], ["100.00 % · minecraft:plains · 1"]);
}

#[test]
fn the_list_can_be_filtered() {
    let server = Server::new("biomelist");
    assert_eq!(
        server.type_line("/biomelist"),
        ["Biomes: 2", "minecraft:desert", "minecraft:plains"]
    );
    assert_eq!(
        server.type_line("/biomels Pla"),
        ["Biomes: 1", "minecraft:plains"]
    );
    assert_eq!(
        server.type_line("/biomelist -p 2")[0],
        "The last page is 1."
    );
}
