//! `/[0d][45d]` and `/[3][20]`: ground that is this steep, or that has a place so many blocks
//! lower nearby.

use crate::common::pos::{BlockIndex, SectionPos};
use crate::common::section::BlockSet;
use crate::common::state::{Fact, StateSet};
use crate::mask::{Mask, MaskPlan};
use crate::op::Reach;
use crate::parse::Named;
use crate::world::OldWorld;

/// How far up and down the surface is searched.
const HEIGHT: i32 = 128;
/// How many blocks away the surface is compared.
const AWAY: i32 = 2;
/// The sections above and below the own one in which a search can end: up to the own surface and
/// from there on to that of another column.
const LOWEST: i32 = -HEIGHT / 16;
const LAYERS: usize = (HEIGHT / 16 * 3 + 1).unsigned_abs() as usize;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["/"],
    usage: "[min][max][-o] or [min d][max d][-o]",
    example: "/[0d][45d]",
    text: "pattern-mask.mask.slope",
    parse: |reader| {
        let all = 0.0..=f64::from(HEIGHT);
        let (min, in_degrees) =
            reader.bracket(|reader| Ok((reader.number(all.clone())?, reader.eat("d"))))?;
        let max = reader.bracket(|reader| {
            let max = reader.number(all)?;
            if in_degrees {
                reader.expect('d')?;
            }
            Ok(max)
        })?;
        let only_top = reader.optional_bracket(|reader| {
            reader.expect('-')?;
            reader.expect('o')
        })?;
        Ok(MaskPlan::other(Slope {
            ground: reader.context().states.with_fact(Fact::Solid).clone(),
            in_degrees,
            min,
            max,
            only_top: only_top.is_some(),
        }))
    },
};

#[derive(Debug)]
struct Slope {
    ground: StateSet,
    in_degrees: bool,
    min: f64,
    max: f64,
    /// Whether only the highest block of the ground matches, not those below it.
    only_top: bool,
}

/// The ground around a section, each section of it looked at when it is first needed.
struct Ground<'a> {
    states: &'a StateSet,
    at: SectionPos,
    old: &'a dyn OldWorld,
    found: [Option<Box<BlockSet>>; LAYERS * 9],
}

impl Ground<'_> {
    /// Whether there is ground; coordinates count from the section on.
    fn is_at(&mut self, [x, y, z]: [i32; 3]) -> bool {
        let step = [x >> 4, y >> 4, z >> 4];
        let place = ((step[1] - LOWEST) * 3 + step[2] + 1) * 3 + step[0] + 1;
        let Some(found) = usize::try_from(place).ok().and_then(|p| self.found.get_mut(p)) else {
            return false;
        };
        let found = found.get_or_insert_with(|| {
            let content = self.old.section(self.at.offset(step));
            let ground = content.map(|content| content.blocks.matching(self.states));
            Box::new(ground.unwrap_or(BlockSet::EMPTY))
        });
        found.contains(BlockIndex::at(x & 15, y & 15, z & 15))
    }

    /// The height of the surface of a column that is nearest to `y`: up from there inside the
    /// ground, otherwise down.
    fn surface(&mut self, x: i32, y: i32, z: i32) -> Option<i32> {
        if self.is_at([x, y, z]) {
            let above = (y + 1..=y + HEIGHT).find(|&y| !self.is_at([x, y, z]));
            return above.map(|above| above - 1);
        }
        (y - HEIGHT..y).rev().find(|&y| self.is_at([x, y, z]))
    }
}

impl Slope {
    /// Whether the surface at this block is as steep as wanted.
    fn matches(&self, ground: &mut Ground<'_>, x: i32, y: i32, z: i32) -> bool {
        let mut most = 0.0_f64;
        for dz in -AWAY..=AWAY {
            for dx in -AWAY..=AWAY {
                // For degrees only the eight places straight and diagonally away count.
                let is_ray = dx % AWAY == 0 && dz % AWAY == 0;
                if (dx, dz) == (0, 0) || self.in_degrees && !is_ray {
                    continue;
                }
                let there = ground.surface(x + dx, y, z + dz);
                let lower = f64::from(y - there.unwrap_or(y - HEIGHT));
                most = most.max(if self.in_degrees {
                    lower.abs() / f64::from(dx).hypot(f64::from(dz))
                } else {
                    lower
                });
            }
        }
        if self.in_degrees {
            most = most.atan().to_degrees();
        }
        self.min <= most && most <= self.max
    }
}

impl Mask for Slope {
    fn reach(&self) -> Reach {
        Reach::columns(AWAY.unsigned_abs())
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        let Some(content) = old.section(at) else {
            *set = BlockSet::EMPTY;
            return;
        };
        content.blocks.retain_matching(set, &self.ground);
        let mut ground = Ground {
            states: &self.ground,
            at,
            old,
            found: std::array::from_fn(|_| None),
        };
        for (z, x) in (0..16).flat_map(|z| (0..16).map(move |x| (z, x))) {
            // The surface above the block that was looked at last, and whether it is right.
            let mut above: Option<(Option<i32>, bool)> = None;
            for y in (0..16).rev() {
                if !ground.is_at([x, y, z]) {
                    above = None;
                    continue;
                }
                let block = BlockIndex::at(x, y, z);
                let (surface, matches) = *above.get_or_insert_with(|| {
                    let surface = if y < 15 {
                        Some(y)
                    } else {
                        ground.surface(x, y, z)
                    };
                    let matches = |y| self.matches(&mut ground, x, y, z);
                    (surface, surface.is_some_and(matches))
                });
                if !matches || self.only_top && surface != Some(y) {
                    set.remove(block);
                }
            }
        }
    }
}
