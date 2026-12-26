//! The commands of the utility area, carried out in a simulated world. The player stands at
//! 10, 64, -5 and looks south.

use souledit_core::sim::SimWorld;

use crate::limits::UNRESTRICTED;
use crate::testing::Server;
use crate::testing::world::{at, empty, put, run};

/// Sets every block of a box.
fn fill(world: &mut SimWorld, min: [i32; 3], max: [i32; 3], state: &str) {
    for y in min[1]..=max[1] {
        for z in min[2]..=max[2] {
            for x in min[0]..=max[0] {
                put(world, [x, y, z], state);
            }
        }
    }
}

/// How many blocks of a box are of this kind.
fn count(world: &SimWorld, min: [i32; 3], max: [i32; 3], kind: &str) -> usize {
    let places = (min[1]..=max[1]).flat_map(|y| {
        (min[2]..=max[2]).flat_map(move |z| (min[0]..=max[0]).map(move |x| [x, y, z]))
    });
    places
        .filter(|&place| at(world, place).starts_with(kind))
        .count()
}

const LOW: [i32; 3] = [0, 50, -15];
const HIGH: [i32; 3] = [20, 78, 5];

/// Stone with a pit of 3 x 3 below the player, four blocks deep, that has a branch to the east in
/// its third layer.
fn pit() -> SimWorld {
    let mut world = empty();
    fill(&mut world, LOW, [20, 64, 5], "stone");
    fill(&mut world, [9, 61, -6], [11, 64, -4], "air");
    fill(&mut world, [12, 62, -5], [14, 62, -5], "air");
    world
}

#[test]
fn a_hole_is_filled_as_deep_as_typed() {
    // A roof with a chimney of 3 x 3 x 4 above the player.
    let mut old = pit();
    fill(&mut old, [0, 65, -15], [20, 69, 5], "stone");
    fill(&mut old, [9, 65, -6], [11, 68, -4], "air");
    for (line, changed) in [
        ("//fill dirt 5", 9),
        ("//fill dirt 0", 1),
        ("//fill dirt 0.4 3", 3),
        ("//fill dirt 5 2", 18),
        ("//fill dirt 5 99", 36),
        ("//fill dirt 5 99 up", 45),
        // The first layer stands upright and reaches into chimney and branch.
        ("//fill dirt 5 north", 27),
        ("//fill dirt 5 2 north", 51),
        ("//fillr dirt 5", 39),
        ("//fillr dirt 5 2", 18),
        ("//fillr dirt 5 3", 30),
        ("//fillr dirt 3", 29),
    ] {
        let (server, mut world) = (Server::new("fill"), old.clone());
        let told = run(&server, &mut world, line);
        let noun = if changed == 1 { "block" } else { "blocks" };
        let expected = format!("{changed} {noun} changed");
        assert!(told[0].starts_with(&expected), "{line}: {told:?}");
        assert_eq!(count(&world, LOW, HIGH, "dirt"), changed, "{line}");
    }
    let (server, mut world) = (Server::new("fill-stone"), pit());
    put(&mut world, [10, 64, -5], "stone");
    for line in ["//fill dirt 5", "//fillr dirt 5"] {
        assert_eq!(
            run(&server, &mut world, line),
            ["There is no air here to fill."]
        );
    }
}

#[test]
fn draining_takes_all_connected_fluid_within_the_radius() {
    let lake = || {
        let mut world = pit();
        fill(&mut world, [9, 61, -6], [11, 63, -4], "water[level=0]");
        fill(&mut world, [12, 62, -5], [14, 62, -5], "water[level=2]");
        put(&mut world, [9, 61, -6], "lava");
        put(&mut world, [10, 61, -5], "bubble_column");
        put(&mut world, [15, 62, -5], "spruce_stairs[waterlogged=true]");
        put(&mut world, [16, 62, -5], "water[level=1]");
        put(&mut world, [18, 62, -5], "water[level=1]");
        world
    };
    let wet = ["water", "lava", "bubble_column"];
    let left =
        |world: &SimWorld| -> usize { wet.iter().map(|kind| count(world, LOW, HIGH, kind)).sum() };
    // The player stands in the air above the water.
    for (line, changed, rest) in [
        ("//drain 20", 30, 2),
        ("//drain 20 -w", 32, 1),
        ("//drain 1", 5, 27),
    ] {
        let (server, mut world) = (Server::new("drain"), lake());
        let told = run(&server, &mut world, line);
        assert!(
            told[0].starts_with(&format!("{changed} blocks changed")),
            "{line}: {told:?}"
        );
        assert_eq!(left(&world), rest, "{line}");
        let stairs = at(&world, [15, 62, -5]);
        assert_eq!(
            stairs.contains("waterlogged=true"),
            !line.ends_with("-w"),
            "{line}"
        );
    }
    let (server, mut world) = (Server::new("drain-dry"), pit());
    let told = run(&server, &mut world, "//drain 5");
    assert_eq!(told, ["There is no water or lava here."]);
}

#[test]
fn a_search_ends_at_the_limit_and_says_so() {
    let mut server = Server::new("drain-limit");
    server.configure("limits.default.max-volume = 10\nlimits.default.max-radius = 30");
    server.denied.push(UNRESTRICTED);
    let mut world = empty();
    fill(&mut world, LOW, [20, 64, 5], "water[level=0]");
    let told = run(&server, &mut world, "//drain 30");
    assert!(told[0].starts_with("10 blocks changed"), "{told:?}");
    assert_eq!(told[1], "It stopped at your limit of 10 blocks.");
    for line in [
        "//drain 31",
        "//fill stone 30.5",
        "//fillr stone 31",
        "/fixwater 31",
        "/fixlava 31",
        "/removenear stone 31",
        "/replacenear 31 dirt",
        "/snow 31",
        "/thaw 31",
        "/green 31",
        "/extinguish 31",
        "/removeabove 32",
        "/removebelow 32",
    ] {
        let told = server.type_line(line);
        assert!(told[0].contains("At most 30"), "{line}: {told:?}");
    }
    assert!(server.edits.borrow().is_empty());
}

#[test]
fn flowing_fluid_becomes_a_source_below_the_player() {
    let mut world = empty();
    fill(&mut world, [5, 60, -5], [15, 66, -5], "water[level=2]");
    put(&mut world, [10, 61, -5], "bubble_column");
    put(&mut world, [10, 60, -5], "lava[level=3]");
    let server = Server::new("fix");
    let told = run(&server, &mut world, "/fixwater 50");
    assert!(told[0].starts_with("53 blocks changed"), "{told:?}");
    assert_eq!(count(&world, LOW, HIGH, "water[level=0]"), 53);
    assert_eq!(count(&world, LOW, HIGH, "water[level=2]"), 22);
    assert_eq!(at(&world, [10, 61, -5]), "bubble_column");
    let told = run(&server, &mut world, "/fixlava 50");
    assert_eq!(told, ["There is no lava here."]);
    put(&mut world, [10, 63, -5], "lava[level=3]");
    run(&server, &mut world, "//fixlava 50");
    assert_eq!(at(&world, [10, 63, -5]), "lava[level=0]");
    assert_eq!(at(&world, [10, 60, -5]), "lava[level=3]");
}

#[test]
fn columns_and_cubes_are_removed_around_the_player() {
    for (line, changed) in [
        ("/removeabove", 15),
        ("/removeabove 2 3", 27),
        ("/removebelow", 14),
        ("/removebelow 3 2", 50),
        ("//removenear stone 3", 125),
        ("/removenear dirt", 0),
        ("/replacenear 2 dirt", 27),
        ("/replacenear 2 stone dirt -f", 27),
        ("/replacenear 2 sand dirt", 0),
    ] {
        let (server, mut world) = (Server::new("nearby"), empty());
        fill(&mut world, LOW, HIGH, "stone");
        let told = run(&server, &mut world, line);
        let noun = if changed == 1 { "block" } else { "blocks" };
        let expected = format!("{changed} {noun} changed");
        assert!(told[0].starts_with(&expected), "{line}: {told:?}");
        assert_eq!(told.len(), 1, "{line}: {told:?}");
        let left = count(&world, LOW, HIGH, "stone");
        assert_eq!(left, 21 * 21 * 29 - changed, "{line}");
    }
    // The player's own block goes only with those above.
    let (server, mut world) = (Server::new("nearby-below"), empty());
    fill(&mut world, LOW, HIGH, "stone");
    run(&server, &mut world, "/removebelow");
    let own = [[10, 64, -5], [10, 63, -5]].map(|place| at(&world, place));
    assert_eq!(own, ["stone", "air"]);
}

#[test]
fn fire_of_both_kinds_goes_out() {
    let (server, mut world) = (Server::new("extinguish"), empty());
    for (x, kind) in [(10, "fire"), (12, "soul_fire"), (13, "fire"), (11, "stone")] {
        put(&mut world, [x, 64, -5], kind);
    }
    let told = run(&server, &mut world, "/ext 3");
    assert!(told[0].starts_with("2 blocks changed"), "{told:?}");
    assert_eq!(count(&world, LOW, HIGH, "fire"), 1);
    run(&server, &mut world, "/ex");
    assert_eq!(count(&world, LOW, HIGH, "fire"), 0);
}

/// A row from west to east with these blocks at the height of 62 and more above them.
fn ground(blocks: &[&[&str]]) -> SimWorld {
    let mut world = empty();
    for (x, column) in (5..).zip(blocks) {
        for (y, state) in (62..).zip(*column) {
            put(&mut world, [x, y, -5], state);
        }
    }
    world
}

/// What lies in the column at `x` from 62 up to the first air.
fn column(world: &SimWorld, x: i32) -> Vec<String> {
    let states = (62..80).map(|y| at(world, [x, y, -5]));
    states.take_while(|state| state != "air").collect()
}

#[test]
fn snow_covers_what_can_carry_it() {
    let cases: [(&[&str], &[&str], &[&str]); 11] = [
        (
            &["stone"],
            &["stone", "snow[layers=1]"],
            &["stone", "snow[layers=1]"],
        ),
        (
            &["grass_block"],
            &["grass_block[snowy=true]", "snow[layers=1]"],
            &["grass_block[snowy=true]", "snow[layers=1]"],
        ),
        (
            &["dirt", "short_grass"],
            &["dirt", "short_grass"],
            &["dirt", "short_grass"],
        ),
        (&["water[level=0]"], &["ice"], &["ice"]),
        (
            &["water[level=2]"],
            &["water[level=2]"],
            &["water[level=2]"],
        ),
        (&["ice"], &["ice"], &["ice"]),
        (
            &["mud"],
            &["mud", "snow[layers=1]"],
            &["mud", "snow[layers=1]"],
        ),
        (
            &["stone", "snow[layers=7]"],
            &["stone", "snow[layers=7]"],
            &["stone", "snow[layers=8]"],
        ),
        (
            &["stone", "snow[layers=8]"],
            &["stone", "snow[layers=8]"],
            &["stone", "snow_block"],
        ),
        (
            &["spruce_stairs[half=top]"],
            &[
                "spruce_stairs[facing=north,half=top,waterlogged=false]",
                "snow[layers=1]",
            ],
            &[
                "spruce_stairs[facing=north,half=top,waterlogged=false]",
                "snow[layers=1]",
            ],
        ),
        (
            &["spruce_stairs"],
            &["spruce_stairs[facing=north,half=bottom,waterlogged=false]"],
            &["spruce_stairs[facing=north,half=bottom,waterlogged=false]"],
        ),
    ];
    let server = Server::new("snow");
    for (line, stacked) in [("/snow", false), ("//snow 6 3 -s", true)] {
        let mut world = ground(&cases.map(|(before, ..)| before));
        run(&server, &mut world, line);
        for (x, (before, once, more)) in (5..).zip(cases) {
            let expected = if stacked { more } else { once };
            assert_eq!(column(&world, x), expected, "{line} on {before:?}");
        }
    }
    // Below a roof that is higher than the cylinder nothing falls.
    let mut world = ground(&[&["stone"]]);
    fill(&mut world, [0, 70, -15], [20, 72, 5], "stone");
    let told = run(&server, &mut world, "/snow 10 6");
    assert!(told[0].starts_with("0 blocks changed"), "{told:?}");
}

#[test]
fn thaw_melts_the_surface() {
    let (server, mut world) = (
        Server::new("thaw"),
        ground(&[
            &["grass_block[snowy=true]", "snow[layers=3]"],
            &["stone", "ice"],
            &["ice", "stone"],
            &["snow_block"],
        ]),
    );
    run(&server, &mut world, "/thaw");
    let columns = [5, 6, 7, 8].map(|x| column(&world, x).join(" "));
    assert_eq!(
        columns,
        [
            "grass_block[snowy=false]",
            "stone water[level=0]",
            "ice stone",
            "snow_block"
        ]
    );
}

#[test]
fn grass_grows_on_dirt_under_the_sky() {
    let blocks: [&[&str]; 6] = [
        &["dirt"],
        &["dirt", "short_grass"],
        &["dirt", "snow[layers=1]"],
        &["dirt", "water[level=0]"],
        &["dirt", "stone"],
        &["coarse_dirt"],
    ];
    let mut expected = [
        "grass_block[snowy=false]",
        "grass_block[snowy=false] short_grass",
        "grass_block[snowy=true] snow[layers=1]",
        "dirt water[level=0]",
        "dirt stone",
        "coarse_dirt",
    ];
    let server = Server::new("green");
    for line in ["/green", "/green 10 5 -f"] {
        let mut world = ground(&blocks);
        run(&server, &mut world, line);
        let columns = [5, 6, 7, 8, 9, 10].map(|x| column(&world, x).join(" "));
        assert_eq!(columns, expected, "{line}");
        expected[5] = "grass_block[snowy=false]";
    }
}

#[test]
fn a_radius_nobody_has_typed_comes_from_the_settings_and_is_cut_to_the_limit() {
    let mut server = Server::new("defaults");
    let cleared = |server: &Server, line: &str| {
        let mut world = empty();
        fill(&mut world, LOW, HIGH, "stone");
        run(server, &mut world, line);
        count(&world, [0, 64, -5], [20, 64, -5], "air")
    };
    server.configure("defaults = { removenear-radius = 4, snow-radius = 2.5 }");
    // One block less to each side.
    assert_eq!(cleared(&server, "/removenear stone"), 7);
    assert_eq!(cleared(&server, "/removenear stone 2"), 3);
    let usage =
        |server: &Server, name: &str| server.type_line(&format!("//help {name}"))[0].clone();
    assert_eq!(
        usage(&server, "/removenear"),
        "/removenear <mask> [radius=4]"
    );
    assert!(usage(&server, "/snow").starts_with("/snow [radius=2.5] "));

    server.denied.push(UNRESTRICTED);
    server.configure("defaults.removenear-radius = 4\nlimits.default.max-radius = 3");
    let server = server.again();
    assert_eq!(cleared(&server, "/removenear stone"), 5);
    assert_eq!(
        usage(&server, "/removenear"),
        "/removenear <mask> [radius=3]"
    );
    assert!(server.type_line("/removenear stone 4")[0].contains("At most 3"));
}
