//! Brushes that this plugin adds to `SoulEdit`, for everybody who may use one.
//!
//! | Typed | What a click does |
//! |---|---|
//! | `/brush tower <pattern> [radius=1] [height]` | a tower on the block, with the pattern of the player |
//! | `/brush crystal [radius=3]` | blocks that this plugin computes itself |
//! | `/brush stamp [radius] [clipboard]` | pastes a clipboard of this plugin, `house` without a name |
//! | `/brush trouble [radius] <error, nonsense, slow, nothing>` | answers wrongly, to try what comes of it |

use std::time::Duration;

use souledit_api::clipboard::Placed;
use souledit_api::extension::{Brush, Used};
use souledit_api::sdk::{BlockPos, BlockState};
use souledit_api::{Edit, Section, Shape};

/// So long the slow one takes.
const SLOW: Duration = Duration::from_secs(3);
/// The largest crystal, for a call holds no more than 100 sections.
const LARGEST: i32 = 16;

/// All of them.
pub fn all() -> [Brush; 4] {
    [
        Brush::new("tower", tower)
            .usage("[height]")
            .help("A square tower.")
            .pattern()
            .size(1.0)
            .check(|given| height(given).map(drop)),
        Brush::new("crystal", crystal)
            .help("Glass in the shape of two pyramids.")
            .size(3.0),
        Brush::new("stamp", stamp)
            .usage("[clipboard]")
            .help("A clipboard of the arena, without its air.")
            .check(|_| Ok(())),
        Brush::new("trouble", trouble)
            .usage("[error|nonsense|slow|nothing]")
            .help("Answers wrongly on purpose.")
            .check(|_| Ok(())),
    ]
}

fn height(given: &[String]) -> Result<i32, String> {
    let Some(height) = given.first() else {
        return Ok(5);
    };
    let height = height.parse().ok().filter(|high| (1..=64).contains(high));
    height.ok_or_else(|| "A tower is 1 to 64 blocks high.".to_owned())
}

fn moved(at: BlockPos, [x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos {
        x: at.x + x,
        y: at.y + y,
        z: at.z + z,
    }
}

/// The size in whole blocks.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a cast stops at the largest number"
)]
fn blocks(used: &Used) -> i32 {
    (used.size as i32).min(1000)
}

fn tower(used: &Used) -> Result<Option<Edit>, String> {
    let (by, height) = (blocks(used), height(&used.arguments)?);
    let area = Shape::Cuboid {
        world: used.world.clone(),
        corners: [
            moved(used.at, [-by, 1, -by]),
            moved(used.at, [by, height, by]),
        ],
    };
    let pattern = used.pattern.as_ref().ok_or("There is no pattern.")?;
    Ok(Some(Edit::set(area, pattern)))
}

fn crystal(used: &Used) -> Result<Option<Edit>, String> {
    let by = blocks(used).min(LARGEST);
    let glass = BlockState::parse("glass").map_err(|error| error.to_string())?;
    let [low, high] = [-by, by].map(|by| moved(used.at, [by; 3]));
    let sections = |low: i32, high: i32| low >> 4..=high >> 4;
    let mut all = Vec::new();
    for y in sections(low.y, high.y) {
        for z in sections(low.z, high.z) {
            for x in sections(low.x, high.x) {
                let section = Section::from_fn(|index| {
                    let part = |shift: usize| i32::try_from(index >> shift & 15).unwrap_or(0);
                    let far = (x * 16 + part(0) - used.at.x).abs()
                        + (y * 16 + part(8) - used.at.y).abs()
                        + (z * 16 + part(4) - used.at.z).abs();
                    (far <= by).then_some(glass)
                });
                let at = BlockPos { x, y, z };
                all.push(Placed { at, section });
            }
        }
    }
    Ok(Some(Edit::blocks(&used.world, all)))
}

/// Pastes at any size.
#[allow(
    clippy::unnecessary_wraps,
    reason = "this is what a brush has to answer"
)]
fn stamp(used: &Used) -> Result<Option<Edit>, String> {
    let name = used.arguments.first().map_or("house", String::as_str);
    let on = moved(used.at, [0, 1, 0]);
    Ok(Some(Edit::paste(name, &used.world, on).without_air()))
}

fn trouble(used: &Used) -> Result<Option<Edit>, String> {
    match used.arguments.first().map(String::as_str) {
        Some("nothing") => Ok(None),
        Some("nonsense") => {
            // Blocks, but not where the click was.
            let stone = BlockState::parse("stone").map_err(|error| error.to_string())?;
            let section = Section::of(stone);
            let at = BlockPos { x: 0, y: 0, z: 0 };
            let sections = vec![Placed { at, section }];
            Ok(Some(Edit::blocks("minecraft:nowhere", sections)))
        }
        Some("slow") => {
            std::thread::sleep(SLOW);
            let area = Shape::Cuboid {
                world: used.world.clone(),
                corners: [used.at; 2],
            };
            Ok(Some(Edit::set(area, "gold_block")))
        }
        _ => Err("This one never works.".to_owned()),
    }
}
