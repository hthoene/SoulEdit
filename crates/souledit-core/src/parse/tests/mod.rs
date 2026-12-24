//! What patterns and masks can be written like, and what is said about mistakes.

mod looking;

use std::sync::Arc;

use super::{BlockContent, Context, Held, NoBlock, ParseError, ParseErrorKind};
use crate::common::nbt::{Compound, EncodedCompound, Limits, SnbtErrorKind, Tag};
use crate::common::pos::{BlockIndex, BlockPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::testing::Rng;
use crate::expr::ExprErrorKind;
use crate::sim::landscape;
use crate::{mask, pattern, transform};

fn context() -> Context {
    landscape(1).1
}

fn error(result: Result<impl Sized, ParseError>, text: &str) -> (usize, usize, ParseErrorKind) {
    let Err(error) = result else {
        panic!("{text} is accepted");
    };
    (error.at.start, error.at.end, error.kind)
}

#[test]
fn mistakes_in_patterns_are_named_with_their_place() {
    use ParseErrorKind as K;
    let mut context = context();
    let name = str::to_owned;
    let cases = [
        ("", 0, 0, K::NoPattern),
        ("stone,", 6, 6, K::NoPattern),
        ("stone,,dirt", 6, 7, K::NoPattern),
        ("ston", 0, 4, K::UnknownBlock(name("ston"))),
        ("50%stone,50%Ston", 12, 16, K::UnknownBlock(name("ston"))),
        ("35:14", 0, 5, K::BlockNumber(name("35:14"))),
        ("5%dirt", 0, 2, K::SingleShare(5.0)),
        ("stone,[5%dirt]", 7, 9, K::SingleShare(5.0)),
        (
            "0%dirt,stone",
            0,
            1,
            K::OutOfRange {
                min: 0.000_001,
                max: 1e9,
            },
        ),
        ("stone dirt", 6, 7, K::Unexpected('d')),
        ("stone]", 5, 6, K::Unexpected(']')),
        ("[stone", 6, 6, K::Expected(']')),
        ("##", 2, 2, K::NoName),
        ("##woll", 2, 6, K::UnknownTag(name("woll"))),
        ("##nothing", 2, 9, K::EmptyTag(name("nothing"))),
        ("$plain", 1, 6, K::UnknownBiome(name("plain"))),
        ("#nope[1]", 0, 5, K::UnknownPattern(name("#nope"))),
        (
            "oak_log[axis=x,axis=y]",
            15,
            19,
            K::RepeatedProperty(name("axis")),
        ),
        ("oak_log[axis x]", 13, 14, K::Expected('=')),
        (
            "stone{a:1}",
            0,
            5,
            K::NoBlockEntity(name("minecraft:stone")),
        ),
        ("chest{a:}", 8, 8, K::Snbt(SnbtErrorKind::ExpectedValue)),
        ("stone|a", 5, 6, K::NoText(name("minecraft:stone"))),
        ("oak_sign|1|2|3|4|5", 16, 17, K::TooManyLines(4)),
        ("spawner|squit", 8, 13, K::UnknownEntity(name("squit"))),
        ("hand", 0, 4, K::NothingHeld(Held::Hand)),
        ("dirt,slot3", 5, 10, K::NothingHeld(Held::Slot(3))),
        ("slot10", 0, 6, K::UnknownBlock(name("slot10"))),
        ("#clipboard", 10, 10, K::NoClipboard),
        ("#relative[stone]", 9, 10, K::NoPlacement),
        ("#all", 4, 4, K::Expected('[')),
        ("#lighten[yes]", 9, 12, K::NoSwitch),
        ("#color[#ff]", 8, 10, K::NoColor),
        ("#color[255][1]", 14, 14, K::Expected('[')),
        (
            "#simplex[0][stone]",
            9,
            10,
            K::OutOfRange {
                min: 0.01,
                max: 1_000_000.0,
            },
        ),
        ("#linear[1.5%stone,dirt]", 8, 17, K::NoWholeNumber),
        ("#linear[20000%stone,dirt]", 8, 19, K::LongCycle(10_000)),
        ("#offset[0][0][stone]", 14, 14, K::NoNumber),
        (
            "#offset[0][999][0][stone]",
            11,
            14,
            K::OutOfRange {
                min: -128.0,
                max: 128.0,
            },
        ),
        ("#mask[stone][dirt]", 18, 18, K::Expected('[')),
        ("^", 1, 1, K::NoName),
    ];
    for (text, start, end, kind) in cases {
        assert_eq!(
            error(pattern::parse(text, &context), text),
            (start, end, kind),
            "{text}"
        );
    }
    let far = "#offset[100][0][0][#offset[100][0][0][#existing]]";
    assert_eq!(error(pattern::parse(far, &context), far).2, K::TooFar);
    let deep = "[".repeat(5000);
    assert_eq!(error(pattern::parse(&deep, &context), "[[[").2, K::TooDeep);

    let text = "oak_log[axis=up]";
    let (start, end, kind) = error(pattern::parse(text, &context), text);
    let known = ["y", "x", "z"].map(name).to_vec();
    let expected = K::UnknownValue {
        property: name("axis"),
        value: name("up"),
        known,
    };
    assert_eq!((start, end, kind), (13, 15, expected));
    let text = "oak_log[axes=x]";
    let (start, end, kind) = error(pattern::parse(text, &context), text);
    let block = Some(name("minecraft:oak_log"));
    let known = vec![name("axis")];
    let expected = K::UnknownProperty {
        block,
        property: name("axes"),
        known,
    };
    assert_eq!((start, end, kind), (8, 12, expected));

    context.allows_data = false;
    assert_eq!(
        error(pattern::parse("chest{}", &context), "").2,
        K::DataNotAllowed
    );
    assert!(pattern::parse("oak_sign|Hello", &context).is_ok());
    context.forbidden = [context.states.parse("dirt").unwrap()]
        .into_iter()
        .collect();
    for text in [
        "dirt",
        "stone,dirt",
        "^dirt",
        "*dirt",
        "#offset[0][0][0][dirt]",
    ] {
        let kind = K::Forbidden(name("minecraft:dirt"));
        assert_eq!(
            error(pattern::parse(text, &context), text).2,
            kind,
            "{text}"
        );
    }
}

#[test]
fn mistakes_in_transforms_are_named_with_their_place() {
    use ParseErrorKind as K;
    let mut context = context();
    let cases = [
        ("", 0, 0, K::NoTransform),
        ("#offset[1][2][3],", 17, 17, K::NoTransform),
        ("#offset[1][2][3]&", 17, 17, K::NoTransform),
        ("stone", 0, 1, K::NoTransform),
        ("#ofset[1]", 0, 6, K::UnknownTransform("#ofset".to_owned())),
        ("#offset[1][2]", 13, 13, K::Expected('[')),
        (
            "#offset[1][200][0]",
            11,
            14,
            K::OutOfRange {
                min: -128.0,
                max: 128.0,
            },
        ),
        ("30%#spread[1][1][1]", 0, 3, K::LonelyTransform),
        ("#pattern[ston]", 9, 13, K::UnknownBlock("ston".to_owned())),
        (
            "#pattern[stone][#nope]",
            16,
            21,
            K::UnknownTransform("#nope".to_owned()),
        ),
        ("#scale[2][2][2]", 15, 15, K::NoPlacement),
        (
            "#linear[1.5%#offset[0][0][0],#offset[0][0][1]]",
            8,
            28,
            K::NoWholeNumber,
        ),
    ];
    for (text, start, end, kind) in cases {
        let error = error(transform::parse(text, &context), text);
        assert_eq!(error, (start, end, kind), "{text}");
    }
    context.origin = Some(BlockPos::new(0, 0, 0));
    let many = ["#offset[0][1][0]"; 17].join("&");
    assert_eq!(
        error(transform::parse(&many, &context), &many).2,
        K::TooComplex
    );
    for named in transform::named::ALL {
        assert!(
            transform::parse(named.example, &context).is_ok(),
            "{}",
            named.example
        );
    }
    let offered = |text| transform::suggest(text, &context).texts;
    assert!(offered("#offset[1][2][3][#ro").contains(&"#rotate[".to_owned()));
    assert!(offered("#pattern[sto").contains(&"stone".to_owned()));
}

#[test]
fn mistakes_in_masks_are_named_with_their_place() {
    use ParseErrorKind as K;
    let context = context();
    let name = str::to_owned;
    let cases = [
        ("", 0, 0, K::NoMask),
        ("!", 1, 1, K::NoMask),
        ("stone,", 6, 6, K::NoMask),
        ("stone&", 6, 6, K::NoMask),
        ("stone ston", 6, 10, K::UnknownBlock(name("ston"))),
        ("stone(", 5, 6, K::Unexpected('(')),
        ("[stone", 6, 6, K::Expected(']')),
        (
            "%120",
            1,
            4,
            K::OutOfRange {
                min: 0.0,
                max: 100.0,
            },
        ),
        ("%", 1, 1, K::NoNumber),
        (
            "~[stone][3][2]",
            12,
            13,
            K::OutOfRange { min: 3.0, max: 8.0 },
        ),
        ("^open", 1, 2, K::Expected('[')),
        ("#surfac", 0, 7, K::UnknownMask(name("#surfac"))),
        ("#region", 7, 7, K::NoSelection),
        ("#yaxis", 6, 6, K::NoPlacement),
        ("{[1][2]", 1, 2, K::NoPlacement),
        ("/[3d][4]", 7, 8, K::Expected('d')),
        ("#light[0]", 9, 9, K::Expected('[')),
        (
            "stone,[=y<a]",
            10,
            11,
            K::Expression(ExprErrorKind::UnknownVariable(name("a"))),
        ),
        ("=", 1, 1, K::Expression(ExprErrorKind::NoValue)),
        ("#id", 3, 3, K::NoClickedBlock),
    ];
    for (text, start, end, kind) in cases {
        assert_eq!(
            error(mask::parse(text, &context), text),
            (start, end, kind),
            "{text}"
        );
    }
    let nested = format!("{}stone", "~".repeat(8));
    assert_eq!(error(mask::parse(&nested, &context), "~").2, K::TooComplex);
    let long = "!".repeat(5000);
    assert_eq!(error(mask::parse(&long, &context), "!!").2, K::TooDeep);
    assert!(
        mask::parse("#dregion", &context).is_ok(),
        "no selection matches nothing"
    );
}

#[test]
fn spaces_are_free_between_parts() {
    let context = context();
    for text in [
        " stone , dirt ",
        "[ stone,dirt ]",
        "70% stone,30%dirt",
        "oak_log[ axis = x ]",
    ] {
        assert_eq!(
            pattern::parse(text, &context).is_ok(),
            text != "70% stone,30%dirt",
            "{text}"
        );
    }
    for text in [
        " stone , dirt ",
        "stone  & dirt",
        "[ stone dirt ]",
        "! [ stone ]",
        "stone , !dirt",
    ] {
        assert!(mask::parse(text, &context).is_ok(), "{text}");
    }
}

/// The data a pattern gives the blocks.
fn data(text: &str, context: &Context) -> Compound {
    let world = landscape(1).0;
    let at = SectionPos::new(0, 0, 0);
    let mut new = SectionContent::keep(0);
    let pattern = pattern::parse(text, context).unwrap();
    pattern.fill(
        at,
        &world,
        &BlockSet::from_iter([BlockIndex::at(1, 2, 3)]),
        &mut new,
    );
    new.block_entities[0]
        .data
        .decode(Limits::of_bytes(10_000))
        .unwrap()
}

#[test]
fn data_goes_on_top_of_the_block_in_the_hand() {
    let context = context();
    let compound = |text: &str| {
        let Ok(Tag::Compound(compound)) = crate::common::nbt::parse(text, Limits::of_bytes(10_000))
        else {
            panic!("{text}");
        };
        compound
    };
    let held = |state: &str, data: &str| {
        Ok(BlockContent {
            state: context.states.parse(state).unwrap(),
            data: Some(EncodedCompound::new(&compound(data)).unwrap()),
        })
    };
    let blocks = &context.captured.blocks;
    blocks.look_up(Held::Hand, || held("chest", "{a:1,b:{c:1,d:1}}"));
    blocks.look_up(Held::Slot(9), || held("chest", "{a:1}"));
    assert_eq!(
        data("hand[facing=west]{b:{c:2},e:3}", &context),
        compound("{a:1,b:{c:2,d:1},e:3}")
    );
    assert_eq!(data("Slot9", &context), compound("{a:1}"));
    assert_eq!(
        data("player_head|Ann", &context),
        compound("{profile:{name:Ann}}")
    );
    let squid = compound("{SpawnData:{entity:{id:\"minecraft:squid\"}}}");
    assert_eq!(data("spawner|squid", &context), squid);
}

#[test]
fn a_mask_takes_the_kind_from_an_item_and_the_state_from_a_position() {
    let context = context();
    let log = |axis| context.states.parse(&format!("oak_log[axis={axis}]"));
    let blocks = &context.captured.blocks;
    for held in Held::named_in("offhand,Slot2 >pos1") {
        let state = log("x").unwrap();
        blocks.look_up(held, || Ok(BlockContent { state, data: None }));
    }
    blocks.look_up(Held::Hand, || Err(NoBlock::NoPlayer));
    let mut world = landscape(1).0;
    let places = [(1, "x"), (2, "y"), (3, "z")].map(|(x, axis)| (BlockPos::new(x, 2, 3), axis));
    for (at, axis) in places {
        world.set_state(at, log(axis).unwrap());
    }
    let logs = |text: &str| -> Vec<&str> {
        let mut set = places.iter().map(|(at, _)| at.index()).collect();
        let mask = mask::parse(text, &context).unwrap();
        mask.retain(places[0].0.section(), &world, &mut set);
        let matching = places.iter().filter(|(at, _)| set.contains(at.index()));
        matching.map(|(_, axis)| *axis).collect()
    };
    assert_eq!(logs("offhand"), ["x", "y", "z"]);
    assert_eq!(logs("dirt,slot2[axis=z]"), ["z"]);
    assert_eq!(logs("pos1"), ["x"]);
    assert_eq!(logs("!pos1"), ["y", "z"]);
    let text = "stone hand";
    assert_eq!(
        error(mask::parse(text, &context), text),
        (6, 10, ParseErrorKind::NoHands)
    );
}

#[test]
fn suggestions_fit_the_place_that_was_reached() {
    let context = context();
    let cases = [
        ("", 0, "stone"),
        ("", 0, "#offset["),
        ("", 0, "hand"),
        ("dirt,sto", 5, "stone"),
        ("hand,sto", 5, "stone"),
        ("30%dirt,70%sto", 11, "stone"),
        ("minecraft:sto", 0, "minecraft:stone"),
        ("##wo", 2, "wool"),
        ("$", 1, "plains"),
        ("$", 1, "mod:hills"),
        ("#exi", 0, "#existing"),
        ("oak_stairs[facing=west,ha", 23, "half="),
        ("oak_stairs[facing=", 18, "west"),
        ("^[axi", 2, "axis="),
        ("#mask[#sur", 6, "#surface"),
        ("#mask[stone][di", 13, "dirt"),
        ("spawner|", 8, "minecraft:squid"),
    ];
    for (text, from, wanted) in cases {
        let suggestions = pattern::suggest(text, &context);
        let has = suggestions.texts.iter().any(|offered| offered == wanted);
        assert!(suggestions.from == from && has, "{text}: {suggestions:?}");
    }
    for (text, from, wanted) in [
        ("stone >di", 7, "dirt"),
        ("!offh", 1, "offhand"),
        ("!##w", 3, "wool"),
        ("stone,#sol", 6, "#solid"),
        ("~[^=[half=", 10, "top"),
    ] {
        let suggestions = mask::suggest(text, &context);
        let has = suggestions.texts.iter().any(|offered| offered == wanted);
        assert!(suggestions.from == from && has, "{text}: {suggestions:?}");
    }
    for text in ["#offset[1", "%5", "stone "] {
        let suggestions = mask::suggest(text, &context);
        assert!(
            suggestions.texts.iter().all(|t| t != "#solid") || text == "stone ",
            "{text}"
        );
    }
    let used = pattern::suggest("oak_stairs[facing=west,", &context).texts;
    assert!(!used.contains(&"facing=".to_owned()));
}

#[test]
fn damaged_texts_are_refused_without_a_crash() {
    let mut context = context();
    context.clicked = context.states.parse("stone").ok();
    context.captured.selection = Some(Arc::new(context.area));
    let pieces = [
        "stone",
        "oak_log",
        "[",
        "]",
        "[",
        "]",
        ",",
        " ",
        "&",
        "!",
        ">",
        "~",
        "|",
        "%",
        "5",
        "-1",
        "99999999999",
        ".",
        "##",
        "wool",
        "*",
        "^",
        "=",
        "$",
        "plains",
        "#offset",
        "#spread",
        "#mask",
        "#linear",
        "#l3d",
        "#simplex",
        "#color",
        "#lighten",
        "#light",
        "/",
        "@",
        "{",
        "}",
        "a:1",
        "axis=x",
        "ü",
        "\\",
        "\"",
        "chest",
        "oak_sign",
        "[1][1][1]",
        "[stone,dirt]",
        "true",
        "=y",
        "=(",
        "&&",
    ];
    let count = u32::try_from(pieces.len()).unwrap();
    for seed in 0..20_000 {
        let mut rng = Rng::new(seed);
        let text: String = (0..rng.below(12))
            .map(|_| pieces[rng.below(count) as usize])
            .collect();
        for error in [
            pattern::parse(&text, &context).err(),
            mask::parse(&text, &context).err(),
        ]
        .into_iter()
        .flatten()
        {
            assert!(
                text.get(error.at.clone()).is_some(),
                "seed {seed}: {text} {error:?}"
            );
        }
        let suggestions = [
            pattern::suggest(&text, &context),
            mask::suggest(&text, &context),
        ];
        assert!(
            suggestions.iter().all(|s| text.is_char_boundary(s.from)),
            "seed {seed}"
        );
    }
}

#[test]
fn every_text_for_players_exists() {
    let texts = include_str!("../../../../../lang/pattern-mask/en_us.json");
    let source = include_str!("../error.rs");
    let faults = include_str!("../../common/shared.rs").split('"');
    let faults = faults.filter(|s| s.starts_with("pattern-mask.foreign."));
    let keys = source
        .split('"')
        .filter(|s| s.starts_with("pattern-mask.error."))
        .chain(faults);
    let keys: Vec<_> = keys
        .chain(pattern::named::ALL.iter().map(|named| named.text))
        .chain(mask::named::ALL.iter().map(|named| named.text))
        .collect();
    assert!(keys.len() > 60);
    for key in &keys {
        assert!(
            texts.contains(&format!("\"souledit.{key}\":")),
            "{key} is missing"
        );
    }
    for line in texts.lines().filter_map(|line| line.split('"').nth(1)) {
        let used = keys
            .iter()
            .any(|key| line.strip_prefix("souledit.") == Some(key));
        assert!(used, "{line} is not used");
    }
}

#[test]
fn names_are_unique() {
    let unique = |mut names: Vec<&str>| {
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        names.len() == count
    };
    assert!(unique(
        pattern::named::ALL
            .iter()
            .flat_map(|n| n.names)
            .copied()
            .collect()
    ));
    assert!(unique(
        mask::named::ALL
            .iter()
            .flat_map(|n| n.names)
            .copied()
            .collect()
    ));
}
