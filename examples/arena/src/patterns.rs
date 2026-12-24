//! Patterns and masks that this plugin adds to `SoulEdit`, for everybody who types one.
//!
//! | Typed | What it is |
//! |---|---|
//! | `#checker[stone][dirt]` | two blocks in turn, in all directions |
//! | `#grain[stone][dirt]` | one of the two for each block, by chance |
//! | mask `#every[4]` | every fourth layer |
//! | `#trouble[error]` | answers wrongly, also with `nonsense` and `slow`, to try what an edit makes of it |

use std::time::Duration;

use souledit_api::extension::{Asked, Extension, Mask, Pattern};
use souledit_api::sdk::{BlockPos, BlockState};
use souledit_api::section::{BLOCKS, Places, Section};

/// So long the slow one takes for each section.
const SLOW: Duration = Duration::from_millis(20);

/// All of them.
pub fn all() -> Extension {
    let two = |given: &[String]| states(given).map(drop);
    let layers = |given: &[String]| height(given).map(drop);
    Extension::new()
        .pattern(
            Pattern::new("checker", checker)
                .usage("[block][block]")
                .help("Two blocks in turn.")
                .check(two),
        )
        .pattern(
            Pattern::new("grain", grain)
                .usage("[block][block]")
                .help("One of two blocks, by chance.")
                .check(two),
        )
        .pattern(
            Pattern::new("trouble", trouble)
                .usage("[error|nonsense|slow]")
                .help("Answers wrongly on purpose.")
                .check(|_| Ok(())),
        )
        .mask(
            Mask::new("every", every)
                .usage("[layers]")
                .help("Every so many layers.")
                .check(layers),
        )
}

fn states(given: &[String]) -> Result<[BlockState; 2], String> {
    let [first, second] = given else {
        return Err("Two blocks are needed.".to_owned());
    };
    let state = |text| BlockState::parse(text).map_err(|_| format!("There is no block {text}."));
    Ok([state(first)?, state(second)?])
}

fn height(given: &[String]) -> Result<i32, String> {
    let height = given.first().and_then(|text| text.parse().ok());
    let height = height.filter(|height| (1..=64).contains(height));
    height.ok_or_else(|| "A number of layers from 1 to 64 is needed.".to_owned())
}

fn checker(asked: &Asked) -> Result<Section, String> {
    let states = states(&asked.arguments)?;
    Ok(Section::from_fn(|index| {
        let BlockPos { x, y, z } = asked.block(index);
        states.get(usize::from((x ^ y ^ z) & 1 == 1)).copied()
    }))
}

fn grain(asked: &Asked) -> Result<Section, String> {
    let states = states(&asked.arguments)?;
    // The same place always gets the same block, whichever section is asked for first.
    let BlockPos { x, y, z } = asked.at;
    let places = [x, y, z].map(|place| u64::from(place.cast_unsigned()));
    let mut random = places.iter().fold(asked.seed, |random, place| {
        (random ^ place).wrapping_mul(0x9e37_79b9_7f4a_7c15)
    });
    Ok(Section::from_fn(|_| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        states.get(usize::from(random >> 40 & 1 == 1)).copied()
    }))
}

fn trouble(asked: &Asked) -> Result<Section, String> {
    let Some(block) = asked.section.get(0) else {
        return Ok(Section::unchanged());
    };
    match asked.arguments.first().map(String::as_str) {
        Some("nonsense") => {
            // A number that no block has.
            let nonsense = Section::from_raw(vec![u32::MAX], Vec::new());
            nonsense.map_err(|wrong| wrong.to_string())
        }
        Some("slow") => {
            std::thread::sleep(SLOW);
            let other = BlockState::parse("glass").map_err(|error| error.to_string())?;
            Ok(Section::from_fn(|index| {
                Some(if index % 2 == 0 { other } else { block })
            }))
        }
        _ => Err("This one never works.".to_owned()),
    }
}

fn every(asked: &Asked) -> Result<Places, String> {
    let height = height(&asked.arguments)?;
    let mut places = Places::NONE;
    let meant = (0..BLOCKS).filter(|&index| asked.block(index).y.rem_euclid(height) == 0);
    for index in meant {
        places.insert(index);
    }
    Ok(places)
}
