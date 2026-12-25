//! Patterns and masks against slow versions that ask the simulated world block by block, and what
//! holds for every one of them.

use std::collections::HashMap;
use std::sync::Arc;

use crate::common::light::{SectionLight, level};
use crate::common::nbt::{Compound, EncodedCompound, Limits, Tag};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, SectionPos};
use crate::common::section::{BlockEntity, BlockSet, SectionContent};
use crate::common::state::{Direction, Fact, StateId, StateTable};
use crate::common::testing::Rng;
use crate::mask::{self, Mask};
use crate::op::Reach;
use crate::parse::{BlockContent, Context, Tile};
use crate::pattern::{self, Pattern};
use crate::sim::{SimWorld, landscape};
use crate::world::OldWorld;

const SECTIONS: [SectionPos; 5] = [
    SectionPos::new(0, 0, 0),
    SectionPos::new(-1, 0, 0),
    SectionPos::new(0, 1, -1),
    SectionPos::new(1, 2, 1),
    SectionPos::new(0, 2, 0),
];

/// Lets a pattern or mask read only what it has declared.
struct Watched<'a> {
    world: &'a SimWorld,
    at: SectionPos,
    reach: Reach,
    text: &'a str,
}

impl OldWorld for Watched<'_> {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        let allowed = self.at.bounds().grown(self.reach.blocks);
        // In a column any height will do.
        let lowest = SectionPos::new(at.x, self.at.y, at.z);
        let nearest = if self.reach.columns { lowest } else { at };
        assert!(
            allowed.intersection(&nearest.bounds()).is_some(),
            "{} reads {at:?} for {:?}",
            self.text,
            self.at
        );
        self.world.section(at)
    }

    fn light(&self, at: SectionPos) -> Option<&SectionLight> {
        assert!(
            self.reach.light && at == self.at,
            "{} reads light",
            self.text
        );
        self.world.light(at)
    }
}

/// A clipboard of 3 x 2 x 20 blocks: stone, one chest and one gap.
#[derive(Debug)]
struct Small {
    stone: StateId,
    chest: BlockContent,
}

impl Small {
    const SIZE: [i32; 3] = [3, 2, 20];
    const CHEST: BlockPos = BlockPos::new(1, 0, 17);
    const GAP: BlockPos = BlockPos::new(2, 1, 3);
    const PLACE: BlockPos = BlockPos::new(-1, 15, -5);
}

/// Where distances count from.
const ORIGIN: BlockPos = BlockPos::new(3, 20, -2);

impl Tile for Small {
    fn size(&self) -> [u32; 3] {
        Self::SIZE.map(i32::unsigned_abs)
    }

    fn place(&self) -> BlockPos {
        Self::PLACE
    }

    fn fill(
        &self,
        from: &[[i32; 16]; 3],
        set: &BlockSet,
        new: &mut SectionContent,
    ) -> std::io::Result<()> {
        for block in set.iter() {
            let BlockPos { x, y, z } = SectionPos::new(0, 0, 0).block(block);
            let at = |axis: usize, own: i32| from[axis][usize::try_from(own).unwrap()];
            let at = BlockPos::new(at(0, x), at(1, y), at(2, z));
            if at == Self::CHEST {
                new.blocks.set(block, self.chest.state);
                new.block_entities.push(BlockEntity {
                    block,
                    data: self.chest.data.clone().unwrap(),
                });
            } else if at != Self::GAP {
                new.blocks.set(block, self.stone);
            }
        }
        Ok(())
    }
}

fn context(seed: u64) -> (SimWorld, Context) {
    let (world, mut context) = landscape(seed);
    let table = context.states.clone();
    let state = |text: &str| table.parse(text).unwrap();
    let data = Compound::from_iter([(Box::from("own"), Tag::Int(7))]);
    let data = EncodedCompound::new(&data).unwrap();
    let selection = BlockBox::new(BlockPos::new(-5, 3, -9), BlockPos::new(7, 40, 20));
    context.captured.selection = Some(Arc::new(selection));
    context.selection = Some(Arc::new(selection.grown(3)));
    context.clicked = Some(state("spruce_stairs[facing=west]"));
    context.origin = Some(ORIGIN);
    context.captured.clipboard = Some(Arc::new(Small {
        stone: state("stone"),
        chest: BlockContent {
            state: state("chest"),
            data: Some(data),
        },
    }));
    (world, context)
}

type Matches = fn(&SimWorld, &StateTable, BlockPos) -> bool;

fn is(world: &SimWorld, table: &StateTable, at: BlockPos, start: &str) -> bool {
    let state = world.state(at).unwrap_or(table.parse("void_air").unwrap());
    let name = table.block_of(state).unwrap().name();
    if !start.contains('[') {
        return name["minecraft:".len()..].starts_with(start);
    }
    let text = table.text(state).to_string();
    text["minecraft:".len()..].starts_with(start)
}

fn fact(world: &SimWorld, table: &StateTable, at: BlockPos, fact: Fact) -> bool {
    let state = world.state(at).unwrap_or(table.parse("void_air").unwrap());
    table.with_fact(fact).contains(state)
}

fn around(at: BlockPos, count: usize, matches: impl Fn(BlockPos) -> bool) -> usize {
    let sides = Direction::ALL.into_iter().rev().take(count);
    sides
        .filter(|side| matches(at.offset(side.offset())))
        .count()
}

/// The light from the sky and from blocks.
fn light(world: &SimWorld, at: BlockPos) -> [u8; 2] {
    let SectionLight { sky, block } = world.light(at.section()).unwrap();
    [sky, block].map(|levels| level(levels, at.index()))
}

/// The surface of a column that is nearest to a block.
fn surface(world: &SimWorld, table: &StateTable, at: BlockPos) -> i32 {
    let is_ground = |y| fact(world, table, BlockPos { y, ..at }, Fact::Solid);
    if is_ground(at.y) {
        return (at.y..at.y + 128).find(|y| !is_ground(y + 1)).unwrap();
    }
    let below = (at.y - 128..at.y).rev().find(|&y| is_ground(y));
    below.unwrap_or(at.y - 128)
}

/// How steep the ground at a block is, in degrees, and how far down the lowest place nearby lies.
fn slope(world: &SimWorld, table: &StateTable, at: BlockPos) -> Option<(f64, i32)> {
    fact(world, table, at, Fact::Solid).then_some(())?;
    let y = surface(world, table, at);
    let top = BlockPos { y, ..at };
    let drop = |x, z| y - surface(world, table, top.offset([x, 0, z]));
    let mut lowest = 0;
    for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
        lowest = lowest.max(drop(x, z));
    }
    Some((steepness(world, table, top, 2), lowest))
}

/// How steep the surface at a block is, measured over so many blocks.
fn steepness(world: &SimWorld, table: &StateTable, top: BlockPos, away: i32) -> f64 {
    let sides = (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x * away, z * away)));
    let steep = sides.filter(|&side| side != (0, 0)).map(|(x, z)| {
        let drop = top.y - surface(world, table, top.offset([x, 0, z]));
        (f64::from(drop.abs()) / f64::from(x * x + z * z).sqrt())
            .atan()
            .to_degrees()
    });
    steep.fold(0.0, f64::max)
}

fn biome(world: &SimWorld, at: BlockPos) -> u16 {
    let section = world.section(at.section()).unwrap();
    section.biomes.as_ref().unwrap().get(at.index()).get()
}

const MASKS: &[(&str, Matches)] = &[
    ("stone", |w, t, p| is(w, t, p, "stone")),
    ("OAK_STAIRS[half=top]", |w, t, p| is(w, t, p, "oak_stairs")),
    ("oak_stairs[facing=north]", |_, _, _| false),
    ("##wool", |w, t, p| is(w, t, p, "red_wool")),
    ("stone,dirt", |w, t, p| {
        is(w, t, p, "stone") || is(w, t, p, "dirt")
    }),
    ("!stone,dirt", |w, t, p| {
        !is(w, t, p, "stone") && !is(w, t, p, "dirt")
    }),
    ("stone,!dirt", |w, t, p| !is(w, t, p, "dirt")),
    ("![dirt],dirt", |_, _, _| true),
    ("true", |_, _, _| true),
    ("false", |_, _, _| false),
    ("stone,dirt >air", |w, t, p| {
        let block = is(w, t, p, "stone") || is(w, t, p, "dirt");
        block && is(w, t, p.offset([0, -1, 0]), "air")
    }),
    ("stone&<air", |w, t, p| {
        is(w, t, p, "stone") && is(w, t, p.offset([0, 1, 0]), "air")
    }),
    ("<void_air", |_, _, p| p.y == 47),
    (">!#existing", |w, t, p| {
        fact(w, t, p.offset([0, -1, 0]), Fact::Air)
    }),
    ("~stone", |w, t, p| {
        around(p, 6, |p| is(w, t, p, "stone")) > 0
    }),
    ("~[stone][2]", |w, t, p| {
        around(p, 6, |p| is(w, t, p, "stone")) >= 2
    }),
    ("~[#air][0][1]", |w, t, p| {
        around(p, 6, |p| fact(w, t, p, Fact::Air)) <= 1
    }),
    ("~[#solid][3][5]", |w, t, p| {
        (3..=5).contains(&around(p, 6, |p| fact(w, t, p, Fact::Solid)))
    }),
    ("|dirt", |w, t, p| around(p, 4, |p| is(w, t, p, "dirt")) > 0),
    ("|[#existing][4]", |w, t, p| {
        around(p, 4, |p| !fact(w, t, p, Fact::Air)) == 4
    }),
    (">~stone", |w, t, p| {
        around(p.offset([0, -1, 0]), 6, |p| is(w, t, p, "stone")) > 0
    }),
    ("~~water", |w, t, p| {
        around(p, 6, |p| around(p, 6, |p| is(w, t, p, "water")) > 0) > 0
    }),
    ("stone,>dirt", |w, t, p| {
        is(w, t, p, "stone") || is(w, t, p.offset([0, -1, 0]), "dirt")
    }),
    ("!>dirt", |w, t, p| !is(w, t, p.offset([0, -1, 0]), "dirt")),
    ("^[half=top]", |w, t, p| !is(w, t, p, "spruce_stairs")),
    ("^=[half=top]", |w, t, p| is(w, t, p, "oak_stairs")),
    ("$plains", |w, _, p| biome(w, p) == 0),
    ("$mod:hills,$desert", |w, _, p| biome(w, p) > 0),
    ("#existing", |w, t, p| !fact(w, t, p, Fact::Air)),
    ("#air", |w, t, p| fact(w, t, p, Fact::Air)),
    ("#solid", |w, t, p| fact(w, t, p, Fact::Solid)),
    ("#fullcube", |w, t, p| fact(w, t, p, Fact::FullCube)),
    ("#liquid", |w, t, p| is(w, t, p, "water")),
    ("#surface", |w, t, p| {
        !fact(w, t, p, Fact::Air) && around(p, 6, |p| fact(w, t, p, Fact::Air)) > 0
    }),
    ("#region", |_, _, p| {
        BlockBox::new(BlockPos::new(-5, 3, -9), BlockPos::new(7, 40, 20)).contains(p)
    }),
    ("#dregion", |_, _, p| {
        BlockBox::new(BlockPos::new(-8, 0, -12), BlockPos::new(10, 43, 23)).contains(p)
    }),
    ("#offset[3][-18][-1][stone]", |w, t, p| {
        is(w, t, p.offset([3, -18, -1]), "stone")
    }),
    ("#offset[0][40][0][>[dirt]]", |w, t, p| {
        is(w, t, p.offset([0, 39, 0]), "dirt")
    }),
    ("=x^2+(z-1)^2<=50", |_, _, p| {
        p.x * p.x + (p.z - 1) * (p.z - 1) <= 50
    }),
    ("=y%3==1&&z>2,stone&dirt,=(y < 9)", |w, t, p| {
        let one = p.y % 3 == 1 && p.z > 2 || is(w, t, p, "stone");
        one && (is(w, t, p, "dirt") || p.y < 9)
    }),
    ("#offset[0][3][0][=y>20]", |_, _, p| p.y > 17),
    ("=queryRel(0,1,0,1,0) !=query(x-1,y,z,3,0)", |w, t, p| {
        let above = is(w, t, p.offset([0, 1, 0]), "stone");
        above && !is(w, t, p.offset([-1, 0, 0]), "dirt")
    }),
    ("#wall", |w, t, p| {
        !fact(w, t, p, Fact::Air) && around(p, 4, |p| fact(w, t, p, Fact::Air)) > 0
    }),
    ("#clipboard", |w, t, p| {
        let place = Small::PLACE;
        let own = [p.x - place.x, p.y - place.y, p.z - place.z];
        let inside = own
            .iter()
            .zip(Small::SIZE)
            .all(|(own, size)| (0..size).contains(own));
        let own = BlockPos::new(own[0], own[1], own[2]);
        inside && own != Small::GAP && own != Small::CHEST && is(w, t, p, "stone")
    }),
    ("#light[3][9]", |w, _, p| {
        let [sky, block] = light(w, p);
        (3..=9).contains(&sky.max(block))
    }),
    ("#skylight[0][7]", |w, _, p| light(w, p)[0] <= 7),
    ("#blocklight[8][15]", |w, _, p| light(w, p)[1] >= 8),
    ("#haslight", |w, _, p| light(w, p) != [0, 0]),
    ("#nolight", |w, _, p| light(w, p) == [0, 0]),
    ("{[2][8.5]", |_, _, p| {
        let [x, y, z] = [p.x - ORIGIN.x, p.y - ORIGIN.y, p.z - ORIGIN.z];
        (4..=72).contains(&(x * x + y * y + z * z))
    }),
    ("#xaxis", |_, _, p| (p.y, p.z) == (ORIGIN.y, ORIGIN.z)),
    ("#yaxis", |_, _, p| (p.x, p.z) == (ORIGIN.x, ORIGIN.z)),
    ("#zaxis", |_, _, p| (p.x, p.y) == (ORIGIN.x, ORIGIN.y)),
    ("/[3][5]", |w, t, p| {
        slope(w, t, p).is_some_and(|(_, lowest)| (3..=5).contains(&lowest))
    }),
    ("/[50d][62.5d]", |w, t, p| {
        slope(w, t, p).is_some_and(|(steepest, _)| (50.0..=62.5).contains(&steepest))
    }),
    ("/[0][4][-o]", |w, t, p| {
        let is_top = !fact(w, t, p.offset([0, 1, 0]), Fact::Solid);
        is_top && slope(w, t, p).is_some_and(|(_, lowest)| lowest <= 4)
    }),
    ("#surfaceangle[50][62.5]", |w, t, p| {
        let is_top = !fact(w, t, p.offset([0, 1, 0]), Fact::Solid);
        is_top && slope(w, t, p).is_some_and(|(steepest, _)| (50.0..=62.5).contains(&steepest))
    }),
    ("#surfaceangle[60][90][3]", |w, t, p| {
        let is_high = surface(w, t, p) < p.y + 3;
        is_high && slope(w, t, p).is_some_and(|(steepest, _)| steepest >= 60.0)
    }),
    ("#id", |w, t, p| is(w, t, p, "spruce_stairs")),
    ("#iddata", |w, t, p| {
        is(w, t, p, "spruce_stairs[facing=west,half=bottom")
    }),
    ("#data", |w, t, p| {
        is(w, t, p, "spruce_stairs[facing=west,half=bottom")
    }),
];

fn random_set(rng: &mut Rng) -> BlockSet {
    BlockIndex::all().filter(|_| rng.below(3) == 0).collect()
}

#[test]
fn masks_match_what_a_look_at_each_block_says() {
    let mut rng = Rng::new(1);
    for seed in 0..2 {
        let (world, context) = context(seed);
        for (text, matches) in MASKS {
            let mask = mask::parse(text, &context).unwrap_or_else(|e| panic!("{text}: {e}"));
            for at in SECTIONS {
                let asked = random_set(&mut rng);
                let mut set = asked.clone();
                let old = watched(&world, at, mask.reach(), text);
                mask.retain(at, &old, &mut set);
                for block in BlockIndex::all() {
                    let pos = at.block(block);
                    let expected = asked.contains(block) && matches(&world, &context.states, pos);
                    assert_eq!(
                        set.contains(block),
                        expected,
                        "{text} at {pos:?}, seed {seed}"
                    );
                }
            }
        }
    }
}

fn watched<'a>(world: &'a SimWorld, at: SectionPos, reach: Reach, text: &'a str) -> Watched<'a> {
    Watched {
        world,
        at,
        reach,
        text,
    }
}

fn filled(
    pattern: &dyn Pattern,
    at: SectionPos,
    old: &dyn OldWorld,
    set: &BlockSet,
) -> SectionContent {
    let mut new = SectionContent::keep(at.y);
    pattern.fill(at, old, set, &mut new);
    new
}

/// What a pattern puts at a block, "keep" replaced by what is there.
type Gives = fn(&SimWorld, &StateTable, BlockPos) -> String;

fn old(world: &SimWorld, table: &StateTable, at: BlockPos) -> String {
    let state = world.state(at).map(|s| table.text(s).to_string());
    state.unwrap_or_default().replace("minecraft:", "")
}

fn shifted(world: &SimWorld, table: &StateTable, at: BlockPos, from: BlockPos) -> String {
    match world.state(from) {
        Some(_) => old(world, table, from),
        None => old(world, table, at),
    }
}

const PATTERNS: &[(&str, Gives)] = &[
    ("dirt", |_, _, _| "dirt".into()),
    ("oak_log[axis=z]", |_, _, _| "oak_log[axis=z]".into()),
    ("[[stone]]", |_, _, _| "stone".into()),
    ("#existing", |w, t, p| old(w, t, p)),
    ("^[half=bottom]", |w, t, p| {
        old(w, t, p).replace("half=top", "half=bottom")
    }),
    ("^spruce_log", |w, t, p| {
        let log = old(w, t, p).contains("axis=x");
        format!("spruce_log[axis={}]", if log { "x" } else { "y" })
    }),
    ("^spruce_stairs[waterlogged=true]", |w, t, p| {
        let text = old(w, t, p);
        let values = |key: &str, all: &[&str]| {
            let named = |v: &&&str| text.contains(&format!("{key}={v}"));
            all.iter().find(named).map_or(all[0], |v| *v).to_owned()
        };
        let facing = values("facing", &["north", "south", "west", "east"]);
        let half = values("half", &["bottom", "top"]);
        format!("spruce_stairs[facing={facing},half={half},waterlogged=true]")
    }),
    ("#mask[~stone][dirt][#existing]", |w, t, p| {
        if around(p, 6, |p| is(w, t, p, "stone")) > 0 {
            "dirt".into()
        } else {
            old(w, t, p)
        }
    }),
    ("#offset[1][-20][3][#existing]", |w, t, p| {
        shifted(w, t, p, p.offset([1, -20, 3]))
    }),
    ("#offset[0][5][0][^[half=bottom]]", |w, t, p| {
        shifted(w, t, p, p.offset([0, 5, 0])).replace(
            "half=top",
            if p.y < 43 { "half=bottom" } else { "half=top" },
        )
    }),
    (
        "#offset[0][-1][0][#offset[17][1][0][#existing]]",
        |w, t, p| shifted(w, t, p, p.offset([17, 0, 0])),
    ),
    ("#offset[5][0][0][stone]", |_, _, _| "stone".into()),
    ("#spread[0][0][0][#existing]", |w, t, p| old(w, t, p)),
    ("#linear[2%stone,dirt,#existing]", |w, t, p| {
        let count = ((p.y - 1) * 32 + p.z + 2) * 34 + p.x + 3;
        match count.rem_euclid(4) {
            0 | 1 => "stone".into(),
            2 => "dirt".into(),
            _ => old(w, t, p),
        }
    }),
    ("#l3d[stone,dirt,sand][2][1][0.5]", |_, _, p| {
        let stripe = p.x.div_euclid(2) + p.y + p.z * 2;
        ["stone", "dirt", "sand"][usize::try_from(stripe.rem_euclid(3)).unwrap()].into()
    }),
    ("=data=14;y<20?1:y<30?35:-1", |w, t, p| match p.y {
        ..20 => "stone".into(),
        20..30 => "red_wool".into(),
        _ => old(w, t, p),
    }),
    ("=x>3?17:300", |w, t, p| {
        if p.x > 3 {
            "oak_log[axis=y]".into()
        } else {
            old(w, t, p)
        }
    }),
    ("#clipboard@[1,0,-4]", |w, t, p| {
        repeated(w, t, p, [p.x + 2, p.y - 1, p.z + 6])
    }),
    ("#!y[#clipboard]", |w, t, p| {
        repeated(w, t, p, [p.x + 3, -1, p.z + 2])
    }),
    ("#relative[#clipboard]", |w, t, p| {
        repeated(w, t, p, [p.x - ORIGIN.x, p.y - ORIGIN.y, p.z - ORIGIN.z])
    }),
    ("#all[stone][#mask[>#air][dirt][#existing]]", |w, t, p| {
        let is_above_air = fact(w, t, p.offset([0, -1, 0]), Fact::Air);
        if is_above_air { "dirt" } else { "stone" }.into()
    }),
    ("#l2d[stone,dirt,sand][2][0.5]", |_, _, p| {
        in_turn(&["stone", "dirt", "sand"], p.x.div_euclid(2) + p.z * 2)
    }),
    ("#relative[#l3d[stone,dirt,sand]]", |_, _, p| {
        let own = p.x - ORIGIN.x + p.y - ORIGIN.y + p.z - ORIGIN.z;
        in_turn(&["stone", "dirt", "sand"], own)
    }),
    ("#relative[#linear[stone,dirt,sand]]", |_, _, p| {
        let layer = (p.y - ORIGIN.y) * 32 + p.z - ORIGIN.z;
        in_turn(&["stone", "dirt", "sand"], layer * 34 + p.x - ORIGIN.x)
    }),
    ("#~[=x==0?1:3]", |_, _, p| {
        if p.x == ORIGIN.x { "stone" } else { "dirt" }.into()
    }),
    ("#!y[#l3d[stone,dirt]]", |_, _, p| {
        in_turn(&["stone", "dirt"], p.x + p.z)
    }),
    ("#!x[#!z[=x+y+z==20?1:3]]", |_, _, p| {
        if p.y == 20 { "stone" } else { "dirt" }.into()
    }),
    ("#!x[#linear[stone,dirt,sand]]", |_, _, p| {
        in_turn(&["stone", "dirt", "sand"], (p.y - 1) * 32 + p.z + 2)
    }),
    ("#buffer[dirt]", |_, _, _| "dirt".into()),
    ("#color[#993333]", |_, _, _| "red_wool".into()),
    ("#color[153][51][51]", |_, _, _| "red_wool".into()),
    ("#desaturate[0]", |w, t, p| old(w, t, p)),
    ("#saturate[255][0][0][0]", |w, t, p| old(w, t, p)),
    ("#averagecolor[#ff0000][0]", |w, t, p| old(w, t, p)),
    ("#solidspread[0][0][0][#existing]", |w, t, p| old(w, t, p)),
    ("#surfacespread[0][dirt]", |w, t, p| {
        let is_exposed = around(p, 6, |p| fact(w, t, p, Fact::Air)) > 0;
        if is_exposed && !fact(w, t, p, Fact::Air) {
            "dirt".into()
        } else {
            old(w, t, p)
        }
    }),
];

fn in_turn(names: &[&str], number: i32) -> String {
    let length = i32::try_from(names.len()).unwrap();
    names[usize::try_from(number.rem_euclid(length)).unwrap()].into()
}

/// What the endless clipboard has so far from the lowest corner of one of its copies.
fn repeated(world: &SimWorld, table: &StateTable, at: BlockPos, place: [i32; 3]) -> String {
    let [x, y, z] = std::array::from_fn(|axis| place[axis].rem_euclid(Small::SIZE[axis]));
    match BlockPos::new(x, y, z) {
        Small::CHEST => "chest[facing=north,type=single]".into(),
        Small::GAP => old(world, table, at),
        _ => "stone".into(),
    }
}

#[test]
fn patterns_put_what_a_look_at_each_block_says() {
    let mut rng = Rng::new(2);
    let (world, context) = context(5);
    let table = &context.states;
    for (text, gives) in PATTERNS {
        let pattern = pattern::parse(text, &context).unwrap_or_else(|e| panic!("{text}: {e}"));
        for at in SECTIONS {
            let set = random_set(&mut rng);
            let watched = watched(&world, at, pattern.reach(), text);
            let new = filled(&*pattern, at, &watched, &set);
            for block in BlockIndex::all() {
                let pos = at.block(block);
                let state = new.blocks.get(block);
                if !set.contains(block) {
                    assert_eq!(state, StateId::KEEP, "{text} outside of the set");
                    continue;
                }
                let state = match state {
                    StateId::KEEP => old(&world, table, pos),
                    state => table.text(state).to_string().replace("minecraft:", ""),
                };
                assert_eq!(state, gives(&world, table, pos), "{text} at {pos:?}");
            }
        }
    }
}

/// Texts whose answers are random or that consist of many parts.
const MIXED: &[&str] = &[
    "stone,dirt,sand",
    "70%stone,30%dirt",
    "##wool,*oak_log,5%#existing",
    "##*stairs",
    "^##stairs[half=top]",
    "$desert",
    "stone,$desert,#biome[mod:hills]",
    "chest{a:1},stone",
    "#spread[2][1][3][#existing]",
    "#spread[20][0][33][#linear[stone,^spruce_log,$desert,chest{a:1}]]",
    "#mask[%30][stone,dirt][#offset[0][1][0][#existing,sand]]",
    "#mask[~[stone,%10][2] $plains][#clipboard][^oak_stairs]",
    "#all[chest{a:1}][stone,#existing,$desert]",
    "#!y[stone,#simplex[3][dirt,sand,##wool]]",
    "#surfacespread[9][#clipboard]",
    "#solidspread[3][3][3][#lighten]",
    "#buffer2d[#darken[true][60],10%$desert]",
    "#spread[3][3][3][#mask[>#air][dirt][#spread[1][1][1][#existing]]]",
];

type Seen = (StateId, u16, Option<EncodedCompound>);

/// Everything a section says about its blocks.
fn seen(content: &SectionContent) -> Vec<Seen> {
    let mut data: HashMap<_, _> = HashMap::new();
    for entity in &content.block_entities {
        let before = data.insert(entity.block, entity.data.clone());
        assert!(before.is_none(), "two block entities at {:?}", entity.block);
    }
    let biome = |block| {
        content
            .biomes
            .as_ref()
            .map_or(u16::MAX, |b| b.get(block).get())
    };
    BlockIndex::all()
        .map(|block| (content.blocks.get(block), biome(block), data.remove(&block)))
        .collect()
}

#[test]
fn halves_and_repetitions_give_the_same_as_the_whole() {
    let mut rng = Rng::new(3);
    let (world, context_a) = context(9);
    let (_, context_b) = context(9);
    let examples = pattern::named::ALL.iter().map(|named| named.example);
    for text in examples.chain(MIXED.iter().copied()) {
        let parse =
            |context| pattern::parse(text, context).unwrap_or_else(|e| panic!("{text}: {e}"));
        let (pattern, again) = (parse(&context_a), parse(&context_b));
        for at in SECTIONS.into_iter().rev() {
            let old = watched(&world, at, pattern.reach(), text);
            let one = random_set(&mut rng);
            let mut other = BlockSet::FULL;
            other.subtract(&one);
            let whole = seen(&filled(&*pattern, at, &old, &BlockSet::FULL));
            let one = seen(&filled(&*again, at, &old, &one));
            let other = seen(&filled(&*again, at, &old, &other));
            for block in BlockIndex::all().map(BlockIndex::get) {
                let nothing = (StateId::KEEP, u16::MAX, None);
                let parts = [&one[block], &other[block]];
                let part = parts.into_iter().find(|part| **part != nothing);
                assert_eq!(
                    part.unwrap_or(&nothing),
                    &whole[block],
                    "{text}, block {block}"
                );
            }
        }
    }
    let examples = mask::named::ALL.iter().map(|named| named.example);
    for text in examples.chain(["%30,~%10", "#offset[1][1][1][%50] $plains"]) {
        let parse = |context| mask::parse(text, context).unwrap_or_else(|e| panic!("{text}: {e}"));
        let (mask, again) = (parse(&context_a), parse(&context_b));
        for at in SECTIONS.into_iter().rev() {
            let old = watched(&world, at, mask.reach(), text);
            let ask = |mask: &dyn Mask, mut set: BlockSet| {
                mask.retain(at, &old, &mut set);
                set
            };
            let part = random_set(&mut rng);
            let mut expected = ask(&*mask, BlockSet::FULL);
            expected.intersect(&part);
            assert_eq!(ask(&*again, part), expected, "{text}");
        }
    }
}

fn shares(text: &str, seed: u64) -> HashMap<String, u32> {
    let (world, _) = context(0);
    let (_, context) = context(seed);
    let pattern = pattern::parse(text, &context).unwrap();
    let mut found = HashMap::new();
    for y in 0..20 {
        let at = SectionPos::new(3, y, -7);
        let new = filled(&*pattern, at, &world, &BlockSet::FULL);
        for block in BlockIndex::all() {
            let state = context.states.text(new.blocks.get(block)).to_string();
            *found.entry(state.replace("minecraft:", "")).or_default() += 1;
        }
    }
    found
}

#[test]
fn random_choices_have_their_shares_whatever_the_brackets() {
    let expected = [("stone", 60.0), ("dirt", 10.0), ("sand", 10.0), ("", 20.0)];
    for text in [
        "6%stone,1%dirt,1%sand,2%#existing",
        "60%stone,20%[dirt,sand],20%#existing",
        "3%stone,2%[[dirt,sand],#existing]",
    ] {
        let found = shares(text, 1);
        assert_eq!(found.len(), expected.len());
        for (state, share) in expected {
            let percent = f64::from(found[state]) / (20.0 * 40.96);
            assert!((percent - share).abs() < 1.0, "{text}: {percent} % {state}");
        }
        assert_ne!(found, shares(text, 2), "another seed");
    }
    assert_eq!(shares("*oak_stairs[half=top]", 1).len(), 20);
    assert_eq!(shares("##*wool,##wool", 1).len(), 2);
}

#[test]
fn noise_forms_patches_with_the_shares_of_the_blocks() {
    for name in ["#simplex", "#perlin", "#voronoi", "#rmf"] {
        let text = format!("{name}[5][60%stone,40%[dirt,##wool]]");
        let found = shares(&text, 1);
        for (state, share) in [("stone", 60.0), ("dirt", 20.0)] {
            let percent = f64::from(found[state]) / (20.0 * 40.96);
            assert!((percent - share).abs() < 8.0, "{text}: {percent} % {state}");
        }
        assert_eq!(found, shares(&text, 2), "the same patches in every edit");

        let (world, mut context) = context(1);
        let text = text.replace("[5]", "[20]");
        let pattern = pattern::parse(&text, &context).unwrap();
        let at = SectionPos::new(0, 0, 0);
        let new = filled(&*pattern, at, &world, &BlockSet::FULL);
        let state = |x| new.blocks.get(BlockIndex::at(x & 15, x >> 4 & 15, x >> 8));
        let pairs = (0..4096).filter(|x| x & 15 != 15);
        let equal = pairs.filter(|&x| state(x) == state(x + 1)).count();
        assert!(equal > 3840 * 7 / 10, "{text}: {equal} equal neighbours");
        context.has_fixed_noise = false;
        let pattern = pattern::parse(&text, &context).unwrap();
        let other = filled(&*pattern, at, &world, &BlockSet::FULL);
        assert_ne!(seen(&new), seen(&other), "patches of its own");
    }
    let (world, context) = context(1);
    let mask = mask::parse("#simplex[3][20][50]", &context).unwrap();
    let count = |y| {
        let mut set = BlockSet::FULL;
        mask.retain(SectionPos::new(4, y, 0), &world, &mut set);
        set.count()
    };
    let count = (0..20).map(count).sum::<u32>();
    assert!((22_000..27_000).contains(&count), "{count} of 81920");
}

#[test]
fn a_buffer_changes_each_place_once_until_it_is_bound_again() {
    let (world, mut context) = context(1);
    context.marks = Some(Arc::default());
    // Each click reads the text with a context of its own.
    let changed = |text: &str, y, set: &BlockSet| {
        let pattern = pattern::parse(text, &context.clone()).unwrap();
        let new = filled(&*pattern, SectionPos::new(0, y, 0), &world, set);
        new.blocks.blocks_where(|state| state != StateId::KEEP)
    };
    let one: BlockSet = [BlockIndex::at(3, 4, 5)].into_iter().collect();
    assert_eq!(changed("#buffer[stone]", 0, &one), one);
    let mut others = BlockSet::FULL;
    others.subtract(&one);
    assert_eq!(changed("#buffer[dirt]", 0, &BlockSet::FULL), others);
    assert!(changed("#buffer[dirt]", 0, &BlockSet::FULL).is_empty());
    assert_eq!(changed("#buffer[dirt]", 1, &BlockSet::FULL).count(), 4096);

    context.marks = Some(Arc::default());
    let changed = |y, set: &BlockSet| {
        let pattern = pattern::parse("#buffer2d[stone]", &context.clone()).unwrap();
        let new = filled(&*pattern, SectionPos::new(0, y, 0), &world, set);
        new.blocks.blocks_where(|state| state != StateId::KEEP)
    };
    assert_eq!(changed(0, &one), one);
    let above = changed(1, &BlockSet::FULL);
    assert_eq!(above.count(), 4096 - 16);
    assert!(!above.contains(BlockIndex::at(3, 0, 5)));
}

#[test]
fn colours_and_spreads_give_what_their_names_say() {
    let (world, context) = context(3);
    let table = &context.states;
    let at = SectionPos::new(0, 1, 0);
    let compare = |text: &str, check: &dyn Fn(BlockPos, StateId, StateId)| {
        let pattern = pattern::parse(text, &context).unwrap();
        let new = filled(&*pattern, at, &world, &BlockSet::FULL);
        let changed = new.blocks.blocks_where(|state| state != StateId::KEEP);
        assert!(changed.count() > 400, "{text} changes {}", changed.count());
        for block in changed.iter() {
            let pos = at.block(block);
            check(pos, world.state(pos).unwrap(), new.blocks.get(block));
        }
    };
    let lightness = |state| context.colors.of(table, state).unwrap().lightness;
    compare("#lighten", &|_, old, new| {
        assert!(lightness(new) > lightness(old));
    });
    compare("#darken[false][40]", &|_, old, new| {
        assert!(lightness(new) < lightness(old));
    });
    compare("#surfacespread[4][#existing]", &|pos, old, new| {
        let is_air = |state| table.with_fact(Fact::Air).contains(state);
        assert!(!is_air(old) && !is_air(new));
        assert!(around(pos, 6, |p| fact(&world, table, p, Fact::Air)) > 0);
    });
    compare("#solidspread[4][4][4][#existing]", &|_, _, new| {
        assert!(table.with_fact(Fact::Solid).contains(new));
    });
}

#[test]
fn steep_ground_gets_darker_and_level_ground_stays() {
    let (mut world, context) = context(3);
    let table = &context.states;
    // A plain of oak logs, from x = 8 on a slope that gets steeper.
    let [log, air] = ["oak_log", "air"].map(|text| table.parse(text).unwrap());
    let height = |x: i32| 10 + (x - 8).max(0) * (x - 7).max(0) / 2;
    for (x, z) in (-20..=35).flat_map(|x| (-20..=35).map(move |z| (x, z))) {
        for y in 0..48 {
            let state = if y <= height(x) { log } else { air };
            world.set_state(BlockPos::new(x, y, z), state);
        }
    }
    let lightness = |state| context.colors.of(table, state).unwrap().lightness;
    for (text, away) in [("#anglecolor", 1), ("#anglecolor[3]", 3)] {
        let pattern = pattern::parse(text, &context).unwrap();
        let mut found = Vec::new();
        for y in 0..=2 {
            let at = SectionPos::new(0, y, 0);
            let old = watched(&world, at, pattern.reach(), text);
            let new = filled(&*pattern, at, &old, &BlockSet::FULL);
            for block in BlockIndex::all() {
                let pos = at.block(block);
                let state = match new.blocks.get(block) {
                    StateId::KEEP => world.state(pos).unwrap(),
                    state => state,
                };
                if pos.y > height(pos.x) {
                    assert_eq!(state, air, "{text} at {pos:?}");
                    continue;
                }
                let top = BlockPos {
                    y: surface(&world, table, pos),
                    ..pos
                };
                let angle = steepness(&world, table, top, away);
                if angle == 0.0 {
                    assert_eq!(state, log, "{text} at {pos:?}");
                }
                found.push((angle, lightness(state)));
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(found.is_sorted_by(|a, b| a.1 >= b.1), "{text}");
        let (level, steep) = (found[0], found[found.len() - 1]);
        assert!(
            level.0 < 1.0 && level.1 > steep.1,
            "{text}: {level:?}, {steep:?}"
        );
    }
}

#[test]
fn brightness_is_the_light_a_block_gives() {
    let (mut world, context) = context(1);
    let at = SectionPos::new(0, 1, 0);
    let places = [(1, "lava"), (2, "soul_fire"), (3, "stone")];
    for (x, name) in places {
        let state = context.states.parse(name).unwrap();
        world.set_state(at.block(BlockIndex::at(x, 0, 0)), state);
    }
    let count = |text| {
        let mut set = BlockSet::FULL;
        let mask = mask::parse(text, &context).unwrap();
        mask.retain(at, &world, &mut set);
        set.count()
    };
    assert_eq!(count("#brightness[1][15]"), 2);
    assert_eq!(count("#brightness[10][14]"), 1);
    assert_eq!(count("#brightness[0][0]"), 4094);
    assert_eq!(count("#brightness[0][15]"), 4096);
}

#[test]
fn opacity_is_the_light_a_block_takes() {
    let (mut world, context) = context(1);
    let at = SectionPos::new(0, 1, 0);
    let mut placed = BlockSet::EMPTY;
    for (x, name) in (0..).zip(["air", "stone", "water", "oak_leaves", "poppy"]) {
        let place = BlockIndex::at(x, 0, 0);
        let state = context.states.parse(name).unwrap();
        world.set_state(at.block(place), state);
        placed.insert(place);
    }
    let count = |text| {
        let mut set = placed.clone();
        let mask = mask::parse(text, &context).unwrap();
        mask.retain(at, &world, &mut set);
        set.count()
    };
    assert_eq!(count("#opacity[15][15]"), 1);
    assert_eq!(count("#opacity[1][14]"), 2);
    assert_eq!(count("#opacity[0][0]"), 2);
    assert_eq!(count("!#opacity[0][0]"), 3);
    assert!(mask::parse("#opacity[0][16]", &context).is_err());
}

#[test]
fn random_masks_of_one_edit_are_independent() {
    let (world, context) = context(1);
    let count = |mask: &dyn Mask| {
        let mut set = BlockSet::FULL;
        mask.retain(SectionPos::new(0, 1, 0), &world, &mut set);
        set.count()
    };
    let parse = |text| mask::parse(text, &context).unwrap();
    assert!((1900..2200).contains(&count(&*parse("%50"))));
    assert!((900..1150).contains(&count(&*parse("%50 %50"))));
    assert_eq!(count(&*parse("%0")), 0);
    assert_eq!(count(&*parse("%100")), 4096);
}

#[test]
fn blocks_that_come_from_elsewhere_bring_their_data() {
    let (world, context) = context(4);
    let chest = |pos: BlockPos| {
        let data = &world.section(pos.section())?.block_entities;
        let found = data.iter().find(|entity| entity.block == pos.index());
        found.map(|entity| entity.data.clone())
    };
    let at = SectionPos::new(0, 1, 0);
    let entities = |text: &str| {
        let pattern = pattern::parse(text, &context).unwrap();
        let new = filled(&*pattern, at, &world, &BlockSet::FULL);
        let entities = new.block_entities.into_iter();
        let entities: HashMap<_, _> = entities.map(|e| (e.block, e.data)).collect();
        entities
    };
    let above = entities("#offset[0][3][0][#existing]");
    let spread = entities("#spread[4][4][4][#existing]");
    assert!(above.len() > 100 && spread.len() > 100);
    let turned = entities("^[facing=north]");
    for block in BlockIndex::all() {
        let pos = at.block(block);
        assert_eq!(above.get(&block), chest(pos.offset([0, 3, 0])).as_ref());
        assert_eq!(
            turned.get(&block),
            chest(pos).as_ref(),
            "only the state changes"
        );
    }
    assert!(entities("^stone").is_empty() && entities("^spawner").is_empty());
    let given = entities("oak_sign|a\\,b||c");
    assert_eq!(given.len(), 4096);
    let sign = given[&BlockIndex::at(0, 0, 0)].decode(Limits::of_bytes(1000));
    let Some(Tag::Compound(front)) = sign.unwrap().remove("front_text") else {
        panic!("no text on the front");
    };
    let lines = ["a,b", "", "c", ""].map(|line| Tag::String(line.into()));
    assert_eq!(front.get("messages"), Some(&Tag::List(lines.into())));
}
