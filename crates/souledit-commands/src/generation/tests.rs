//! The commands that build, with their edits carried out in a simulated world. The player stands
//! at 10, 64, -5.

use souledit_core::common::biome::BiomeId;
use souledit_core::common::state::StateSet;
use souledit_core::op::Trouble;
use souledit_core::sim::{SimWorld, png, states};
use souledit_core::world::OldWorld;

use crate::limits::UNRESTRICTED;
use crate::testing::Server;
use crate::testing::world::{at, block, empty, put, run, select};

/// How many blocks of a kind lie in a box, and the smallest box around them.
fn found(world: &SimWorld, kind: &str, min: [i32; 3], max: [i32; 3]) -> (u32, [[i32; 3]; 2]) {
    let table = states();
    let is_kind = |state| {
        table
            .text(state)
            .to_string()
            .starts_with(&format!("minecraft:{kind}"))
    };
    let wanted: StateSet = table.states().filter(|&state| is_kind(state)).collect();
    let mut count = 0;
    let mut around = [[i32::MAX; 3], [i32::MIN; 3]];
    for y in min[1]..=max[1] {
        for z in min[2]..=max[2] {
            for x in min[0]..=max[0] {
                let state = world.state(block([x, y, z]));
                if state.is_some_and(|state| wanted.contains(state)) {
                    count += 1;
                    for (axis, place) in [x, y, z].into_iter().enumerate() {
                        around[0][axis] = around[0][axis].min(place);
                        around[1][axis] = around[1][axis].max(place);
                    }
                }
            }
        }
    }
    (count, around)
}

/// The number and the box of the blocks a command builds of stone in empty air.
fn built(line: &str) -> (u32, [[i32; 3]; 2]) {
    let mut world = empty();
    let told = run(&Server::new("generation"), &mut world, line);
    let found = found(&world, "stone", [-15, 40, -30], [35, 90, 20]);
    let noun = if found.0 == 1 { "block" } else { "blocks" };
    let start = format!("{} {noun} changed", found.0);
    assert!(
        told[0].replace(',', "").starts_with(&start),
        "{line}: {told:?}"
    );
    found
}

#[test]
fn shapes_stand_where_the_player_is() {
    for (line, count, min, max) in [
        // A ball of radius 0 is one block.
        ("//sphere stone 0", 1, [10, 64, -5], [10, 64, -5]),
        ("//sphere stone 1", 19, [9, 63, -6], [11, 65, -4]),
        ("//sphere stone 1 -h", 18, [9, 63, -6], [11, 65, -4]),
        ("//hsphere stone 1", 18, [9, 63, -6], [11, 65, -4]),
        ("//sphere stone 0,1,2 -r", 11, [8, 64, -5], [12, 66, -5]),
        ("//cyl stone 1", 9, [9, 64, -6], [11, 64, -4]),
        ("//cyl stone 1,0 3", 9, [10, 64, -6], [10, 66, -4]),
        ("//cyl stone 0,2 -4", 20, [8, 61, -5], [12, 64, -5]),
        ("//cyl stone 1 2 -h", 16, [9, 64, -6], [11, 65, -4]),
        ("//hcyl stone 1 2", 16, [9, 64, -6], [11, 65, -4]),
        ("//cone stone 0,4 3", 19, [6, 64, -5], [14, 66, -5]),
        ("//cone stone 0,4 -3", 19, [6, 62, -5], [14, 64, -5]),
        ("//pyramid stone 1", 1, [10, 64, -5], [10, 64, -5]),
        ("//pyramid stone 3", 35, [8, 64, -7], [12, 66, -3]),
        ("//pyramid stone 3 -h", 25, [8, 64, -7], [12, 66, -3]),
        ("//hpyramid stone 3", 25, [8, 64, -7], [12, 66, -3]),
    ] {
        assert_eq!(built(line), (count, [min, max]), "{line}");
    }
    let hollow = built("//cone stone 9 12 -h 2");
    let whole = built("//cone stone 9 12");
    assert!(hollow.0 < whole.0 && hollow.1 == whole.1);
}

#[test]
fn what_is_too_large_or_impossible_is_refused() {
    let mut server = Server::new("generation-refused");
    server.denied.push(UNRESTRICTED);
    for (line, part) in [
        ("//sphere stone 5,300,5", "256"),
        ("//sphere stone 256", "50,000,000"),
        ("//hpyramid stone 257", "256"),
        ("/pumpkins 300", "256"),
        ("/forestgen 300", "256"),
        ("//cyl stone 3 0", "height"),
        ("//cone stone 3 0", "height"),
        ("//generate stone x", "//wand"),
        ("//ores", "//wand"),
        ("//caves", "//wand"),
        ("//caves 17", "16"),
        ("//caves 8 40 0", "1"),
    ] {
        let told = server.type_line(line).join(" ");
        assert!(told.contains(part), "{line}: {told}");
    }
    select(&server, [0, 60, 0], [4, 64, 4]);
    let told = server.type_line("//g -rc stone x");
    assert!(told[0].contains("-r, -o and -c"), "{told:?}");
    select(&server, [0, 0, 0], [999, 200, 999]);
    let told = server.type_line("//caves");
    assert!(told[0].contains("50,000,000"), "{told:?}");
    assert!(server.edits.borrow().is_empty());
}

#[test]
fn formulas_count_from_where_the_flags_say() {
    for (line, count, min, max) in [
        ("//g stone x>0&&y==1", 10, [3, 64, 0], [4, 64, 4]),
        ("//generate stone x^2+z^2<=1", 65, [0, 60, 0], [4, 64, 4]),
        ("//gen -r stone y==61&&x<2", 10, [0, 61, 0], [1, 61, 4]),
        ("//g -o stone x+y+z==-7", 6, [0, 60, 0], [2, 62, 2]),
        ("//g -c stone x==2", 25, [4, 60, 0], [4, 64, 4]),
        // Only what touches blocks that the formula leaves out, not the edge of the selection.
        ("//g -hc stone x>-2", 25, [1, 60, 0], [1, 64, 4]),
        ("//g stone 1 -h", 0, [i32::MAX; 3], [i32::MIN; 3]),
    ] {
        let server = Server::new("generate");
        let mut world = empty();
        select(&server, [0, 60, 0], [4, 64, 4]);
        run(&server, &mut world, line);
        let found = found(&world, "stone", [-3, 55, -3], [9, 70, 9]);
        assert_eq!(found, (count, [min, max]), "{line}");
    }
}

#[test]
fn a_formula_can_choose_the_block_by_its_old_number() {
    let server = Server::new("generate-number");
    let mut world = empty();
    select(&server, [0, 60, 0], [3, 60, 0]);
    // Wool of another colour, a kind of its own, and one that never existed.
    let line = "//g -r white_wool if(x==1)data=14;if(x==2){type=3;data=0};if(x==3)type=300;1";
    run(&server, &mut world, line);
    let row = |world: &SimWorld| [0, 1, 2, 3].map(|x| at(world, [x, 60, 0]));
    assert_eq!(
        row(&world),
        ["white_wool", "red_wool", "dirt", "white_wool"]
    );
    // Where nothing is chosen a mix stays what it is, and the outside gets nothing.
    run(&server, &mut world, "//g -r stone,stone if(x>1)type=0;x");
    assert_eq!(row(&world), ["white_wool", "stone", "air", "air"]);
}

#[test]
fn a_formula_sets_biomes() {
    let server = Server::new("generate-biome");
    let mut world = empty();
    select(&server, [0, 60, 0], [15, 63, 3]);
    run(&server, &mut world, "//gb desert x>0");
    let biome = |x: i32| {
        let place = block([x, 60, 0]);
        let section = world.section(place.section()).unwrap();
        let biomes = section.biomes.as_ref();
        biomes.map(|biomes| biomes.get(place.index()))
    };
    let desert = BiomeId::new(1);
    assert_eq!([biome(8), biome(15)], [desert; 2]);
    assert_ne!(biome(0), desert);
}

#[test]
fn plants_grow_on_the_ground_around_the_player() {
    let server = Server::new("plants");
    let mut meadow = empty();
    for (x, z) in (-15..=35).flat_map(|x| (-30..=20).map(move |z| (x, z))) {
        put(&mut meadow, [x, 60, z], "grass_block");
    }
    let mut world = meadow.clone();
    let told = run(&server, &mut world, "/forestgen 5 oak 100");
    assert_eq!(told[1], "Trees: 121");
    assert_eq!(
        found(&world, "oak_log", [-15, 40, -30], [35, 90, 20]),
        (121, [[5, 61, -10], [15, 61, 0]])
    );
    let told = server.type_line("/forestgen 5 no-tree");
    assert!(told[0].contains("no-tree"), "{told:?}");

    let mut world = meadow.clone();
    let told = run(&server, &mut world, "/pumpkins 20");
    assert!(told[0].contains("blocks changed"), "{told:?}");
    let count = |kind| found(&world, kind, [-15, 61, -30], [35, 61, 20]).0;
    let (plain, carved, leaves) = (count("pumpkin"), count("carved"), count("oak_leaves"));
    assert!(plain > carved && carved > 0 && leaves > plain + carved);
    assert_eq!(
        found(&world, "air", [-15, 62, -30], [35, 62, 20]).0,
        51 * 51
    );
    assert_eq!(count("grass"), 0);
    // None on bare ground or under water.
    let mut world = empty();
    for (x, z) in (-15..=35).flat_map(|x| (-30..=20).map(move |z| (x, z))) {
        put(&mut world, [x, 60, z], "grass_block");
        put(&mut world, [x, 61, z], "water[level=0]");
    }
    let told = run(&server, &mut world, "/pumpkins 20");
    assert!(told[0].starts_with("0 blocks"), "{told:?}");
}

#[test]
fn ores_replace_only_what_the_mask_matches() {
    let server = Server::new("ore");
    let mut world = empty();
    select(&server, [0, 60, 0], [31, 75, 31]);
    run(&server, &mut world, "//set stone");
    select(&server, [0, 60, 0], [31, 75, 15]);
    run(&server, &mut world, "//set dirt");
    select(&server, [0, 60, 0], [31, 75, 31]);
    run(&server, &mut world, "//ore stone red_wool 8 40 100 70 62");
    let (count, [min, max]) = found(&world, "red_wool", [-5, 55, -5], [40, 80, 40]);
    assert!((300..1_300).contains(&count), "{count}");
    assert!(min[2] >= 16 && min[1] >= 62 && max[1] <= 70);

    let told = server.type_line("//ores");
    assert!(told[0].contains("coal"), "{told:?}");
    server.configure("[ores]\nwool = ['stone', 'white_wool', 5, 40, 100, 60, 75]");
    run(&server, &mut world, "//ores");
    assert!(found(&world, "white_wool", [0, 60, 0], [31, 75, 31]).0 > 100);
    server.configure("[ores]");
    assert!(server.type_line("//ores")[0].contains("[ores]"));
}

const RED: [u8; 4] = [0xa0, 0x20, 0x20, 255];
const NOTHING: [u8; 4] = [0; 4];

#[test]
fn an_image_lies_around_the_player_with_north_at_its_top() {
    let server = Server::new("image");
    server.write("heightmaps/dot.png", png([1, 1], &[RED]));
    let corner = [RED, NOTHING, NOTHING, NOTHING, NOTHING, NOTHING];
    server.write("heightmaps/corner.png", png([3, 2], &corner));
    for (line, count, min, max) in [
        ("//image dot false", 1, [10, 64, -5], [10, 64, -5]),
        ("//image corner.png false", 1, [9, 64, -6], [9, 64, -6]),
        ("//image dot false 100 4,3", 12, [8, 64, -6], [11, 64, -4]),
        ("//image corner false 6,4", 4, [7, 64, -7], [8, 64, -6]),
        // Most of it is see-through then.
        ("//image corner false 1,1", 0, [i32::MAX; 3], [i32::MIN; 3]),
    ] {
        let mut world = empty();
        let told = run(&server, &mut world, line);
        let found = found(&world, "red_wool", [-15, 40, -30], [35, 90, 20]);
        assert_eq!(found, (count, [min, max]), "{line}: {told:?}");
        let noun = if count == 1 { "block" } else { "blocks" };
        assert!(told[0].starts_with(&format!("{count} {noun} changed")));
        assert!(told[1].contains("table of block colours"), "{told:?}");
    }
    let edit = |line: &str| {
        server.type_line(line);
        server.edits.borrow_mut().pop().unwrap()
    };
    let recording = edit("//image dot").recording.unwrap();
    assert_eq!(recording.command, "//image dot");
}

#[test]
fn an_image_that_is_too_large_or_damaged_is_refused() {
    let mut server = Server::new("image-refused");
    server.configure(
        "brush.max-image-size = 16\nlimits.default.max-volume = 100\nconfirm.blocks = 50",
    );
    server.denied.push(UNRESTRICTED);
    server.write("heightmaps/wide.png", png([17, 1], &[RED; 17]));
    server.write("heightmaps/square.png", png([11, 11], &[RED; 121]));
    server.write("heightmaps/bad.png", "no image");
    let mut cut = png([16, 16], &[RED; 256]);
    cut.truncate(50);
    server.write("heightmaps/cut.png", cut);
    for (line, part) in [
        ("//image none", "no image none"),
        ("//image http://x/y.png", "https://"),
        ("//image wide", "17"),
        ("//image square", "121"),
        ("//image bad", "cannot be read"),
        ("//image cut 4,4", "cannot be read"),
        ("//image square 4,x", "whole number"),
        ("//image square 9,9", "81"),
    ] {
        let told = server.type_line(line).join(" ");
        assert!(told.contains(part), "{line}: {told}");
        assert!(server.edits.borrow().is_empty(), "{line}");
    }
    // The last one only asked.
    server.type_line("//confirm");
    assert_eq!(server.edits.borrow().len(), 1);
}

#[test]
fn caves_leave_what_the_settings_name_and_what_holds_water() {
    let server = Server::new("caves");
    let mut world = empty();
    select(&server, [0, 60, 0], [47, 90, 47]);
    run(&server, &mut world, "//set stone");
    for (corners, state) in [
        (([0, 70, 0], [47, 70, 47]), "red_wool"),
        (
            ([0, 80, 0], [47, 80, 47]),
            "spruce_stairs[waterlogged=true]",
        ),
        (([0, 85, 0], [47, 85, 47]), "kelp"),
    ] {
        select(&server, corners.0, corners.1);
        run(&server, &mut world, &format!("//set {state}"));
    }
    select(&server, [0, 60, 0], [47, 90, 47]);
    server.configure("caves.keep = [\"#wool\"]");
    let layer = 48 * 48;
    let count =
        |world: &SimWorld, kind, y: [i32; 2]| found(world, kind, [0, y[0], 0], [47, y[1], 47]).0;
    run(&server, &mut world, "//caves 4 200 1 90 62");
    let dug = count(&world, "air", [60, 90]);
    assert!(dug > 1_000, "{dug}");
    assert_eq!(count(&world, "air", [60, 61]), 0);
    assert_eq!(count(&world, "red_wool", [70, 70]), layer);
    assert_eq!(count(&world, "stone", [79, 79]), layer);
    assert_eq!(count(&world, "spruce_stairs", [80, 80]), layer);
    assert_eq!(count(&world, "stone", [84, 84]), layer);
    assert_eq!(count(&world, "stone", [86, 86]), layer);

    server.configure("caves.keep = [\"#mod:rock\"]");
    let told = server.type_line("//caves");
    assert!(told[0].contains("#mod:rock"), "{told:?}");
}

#[test]
fn features_and_structures_stand_where_the_player_is() {
    let mut server = Server::new("features");
    let mut world = empty();
    let told = run(&server, &mut world, "//feature geode");
    assert!(told[0].starts_with("1 block"), "{told:?}");
    assert_eq!(at(&world, [10, 64, -5]), "red_wool");
    assert_eq!(told.len(), 1);

    let told = run(&server, &mut world, "//structure minecraft:igloo");
    assert_eq!(told[1], "Entities created: 1.");
    assert_eq!(world.all_entities().len(), 1);

    let told = run(&server, &mut world, "//feature mod:rock");
    assert_eq!(
        told,
        ["There is no room for mod:rock here. Nothing has changed."]
    );
    for (line, part) in [
        ("//feature igloo", "no feature"),
        ("//structure geode", "no structure"),
    ] {
        assert!(server.type_line(line)[0].contains(part), "{line}");
    }
    for (trouble, part) in [
        (Trouble::Missing, "native build"),
        (Trouble::Denied, "worldgen.areas"),
        (Trouble::NoGenerator, "this world"),
        (Trouble::Unknown, "no structure minecraft:igloo"),
        (Trouble::NoStart, "in this chunk"),
        (Trouble::TooLarge, "too many chunks"),
    ] {
        server.trouble = Some(trouble);
        let told = run(&server, &mut world, "//structure igloo");
        assert!(told.len() == 1 && told[0].contains(part), "{told:?}");
    }
}
