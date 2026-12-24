//! `#anglecolor`: the ground darker the steeper it is, as if the light came from straight above.

use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::{Fact, StateSet};
use crate::mask::ground::{FARTHEST, Ground};
use crate::op::Reach;
use crate::parse::Named;
use crate::pattern::recolor::shadow;
use crate::pattern::{Pattern, PatternPlan};
use crate::world::OldWorld;

/// How many shades there are between the full light and none.
const SHADES: u8 = 16;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#anglecolor"],
    usage: "[distance=1]",
    example: "#anglecolor[2]",
    text: "pattern-mask.pattern.angle-color",
    parse: |reader| {
        let distance = reader.optional_bracket(|r| r.integer(1..=FARTHEST))?;
        let context = reader.context();
        let shade = |shade| {
            let light = 1.0 - f32::from(shade) / f32::from(SHADES);
            shadow(reader, light).into_pattern(context)
        };
        Ok(PatternPlan::other(AngleColor {
            ground: context.states.with_fact(Fact::Solid).clone(),
            distance: distance.unwrap_or(1),
            shades: (1..=SHADES).map(shade).collect(),
        }))
    },
};

#[derive(Debug)]
struct AngleColor {
    ground: StateSet,
    distance: i32,
    /// The patterns that darken, the lightest first.
    shades: Vec<Box<dyn Pattern>>,
}

/// The number of the shade for ground that rises so many blocks per block, 0 for none.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "from 0 to the number of shades"
)]
fn shade(steepness: f64) -> usize {
    // What falls on a slope is the cosine of its angle; eyes see the cube root of that.
    let light = steepness.hypot(1.0).recip().cbrt();
    ((1.0 - light) * f64::from(SHADES)).round() as usize
}

impl Pattern for AngleColor {
    fn reach(&self) -> Reach {
        Reach::columns(self.distance.unsigned_abs())
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let mut parts = [const { BlockSet::EMPTY }; SHADES as usize + 1];
        let look = |ground: &mut Ground<'_>, at| shade(ground.steepness(at, self.distance));
        Ground::new(&self.ground, at, old).below_surface(set, look, |block, _, shade| {
            parts[shade].insert(block);
        });
        for (shade, part) in self.shades.iter().zip(&parts[1..]) {
            if !part.is_empty() {
                shade.fill(at, old, part, new);
            }
        }
    }
}
