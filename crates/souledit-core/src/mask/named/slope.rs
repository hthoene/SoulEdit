//! `/[0d][45d]` and `/[3][20]`: ground that is this steep, or that has a place so many blocks
//! lower nearby. Also the mask of `#surfaceangle`.

use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::common::state::{Fact, StateSet};
use crate::mask::ground::{Ground, HEIGHT};
use crate::mask::{Mask, MaskPlan};
use crate::op::Reach;
use crate::parse::{Named, Reader};
use crate::world::OldWorld;

/// How many blocks away the surface is compared.
const AWAY: i32 = 2;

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
        let depth = only_top.map_or(i32::MAX, |()| 1);
        Ok(slope(reader, in_degrees, [min, max], depth))
    },
};

/// The top `depth` blocks of the ground where it is this steep.
pub(super) fn slope(
    reader: &Reader<'_>,
    in_degrees: bool,
    [min, max]: [f64; 2],
    depth: i32,
) -> MaskPlan {
    MaskPlan::other(Slope {
        ground: reader.context().states.with_fact(Fact::Solid).clone(),
        in_degrees,
        min,
        max,
        depth,
    })
}

#[derive(Debug)]
struct Slope {
    ground: StateSet,
    in_degrees: bool,
    min: f64,
    max: f64,
    /// How many blocks match from the surface down.
    depth: i32,
}

impl Slope {
    /// Whether the surface at this block is as steep as wanted.
    fn matches(&self, ground: &mut Ground<'_>, at: [i32; 3]) -> bool {
        let most = if self.in_degrees {
            ground.steepness(at, AWAY).atan().to_degrees()
        } else {
            let mut lowest = 0;
            for (dz, dx) in (-AWAY..=AWAY).flat_map(|dz| (-AWAY..=AWAY).map(move |dx| (dz, dx))) {
                if (dx, dz) != (0, 0) {
                    lowest = lowest.max(ground.drop(at, [dx, dz]));
                }
            }
            f64::from(lowest)
        };
        self.min <= most && most <= self.max
    }
}

impl Mask for Slope {
    fn reach(&self) -> Reach {
        Reach::columns(AWAY.unsigned_abs())
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        let asked = std::mem::replace(set, BlockSet::EMPTY);
        let look = |ground: &mut Ground<'_>, at| self.matches(ground, at);
        Ground::new(&self.ground, at, old).below_surface(&asked, look, |block, below, matches| {
            if matches && below < self.depth {
                set.insert(block);
            }
        });
    }
}
