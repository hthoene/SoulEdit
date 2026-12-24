//! `#spread`: what a pattern puts at a random position nearby.

use crate::common::pos::SectionPos;
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::op::Reach;
use crate::parse::{MAX_DISTANCE, Named, ParseError, Reader};
use crate::pattern::scattered::{Grid, Scattered};
use crate::pattern::{Pattern, PatternPlan, elsewhere};
use crate::world::OldWorld;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#spread"],
    usage: "[dx][dy][dz][pattern]",
    example: "#spread[2][1][2][#existing]",
    text: "pattern-mask.pattern.spread",
    parse: spread,
};

/// Reads the arguments of a spread.
pub(super) fn spread(reader: &mut Reader<'_>) -> Result<PatternPlan, ParseError> {
    let mut distances = [0; 3];
    for distance in &mut distances {
        *distance = reader.bracket(|r| r.integer(0..=MAX_DISTANCE))?;
    }
    let start = reader.at();
    let plan = reader.bracket(elsewhere)?;
    if plan.is_same_everywhere() {
        return Ok(plan);
    }
    let grid = distances.map(Grid::new);
    let sections: u64 = grid.iter().map(|axis| axis.sections as u64).product();
    let looks = plan.looks().saturating_mul(sections);
    reader.check_looks(start, looks)?;
    let context = reader.context();
    let spread = Spread {
        blocks: Scattered::new(plan.into_pattern(context), grid),
        random: context.random(),
    };
    Ok(PatternPlan::looking(Box::new(spread), looks))
}

#[derive(Debug)]
struct Spread {
    blocks: Scattered,
    random: PositionRandom,
}

impl Pattern for Spread {
    fn reach(&self) -> Reach {
        self.blocks.reach()
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let [x, y, z] = self.blocks.grid;
        let step = |pos| {
            let random = self.random.at(pos);
            [x.step(random), y.step(random >> 21), z.step(random >> 42)]
        };
        self.blocks.fill((at, old), set, step, new);
    }
}
