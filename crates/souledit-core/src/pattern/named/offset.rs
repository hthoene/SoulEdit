//! `#offset`: what a pattern puts at a shifted position.

use crate::common::buffers::Buffers;
use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::op::Reach;
use crate::parse::{MAX_DISTANCE, Named};
use crate::pattern::gather::{Source, coordinates, copy_pattern, for_sources, place};
use crate::pattern::{Pattern, PatternPlan, elsewhere};
use crate::world::OldWorld;

/// How many sections the shifted blocks of a section can lie in.
const SECTIONS: u64 = 8;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#offset"],
    usage: "[dx][dy][dz][pattern]",
    example: "#offset[0][3][0][#existing]",
    text: "pattern-mask.pattern.offset",
    parse: |reader| {
        let mut offset = [0; 3];
        for distance in &mut offset {
            *distance = reader.bracket(|r| r.integer(-MAX_DISTANCE..=MAX_DISTANCE))?;
        }
        let start = reader.at();
        let plan = reader.bracket(elsewhere)?;
        if plan.is_same_everywhere() {
            return Ok(plan);
        }
        let looks = plan.looks().saturating_mul(SECTIONS);
        reader.check_looks(start, looks)?;
        let shifted = Shifted {
            pattern: plan.into_pattern(reader.context()),
            offset,
            buffers: Buffers::default(),
        };
        Ok(PatternPlan::looking(Box::new(shifted), looks))
    },
};

#[derive(Debug)]
struct Shifted {
    pattern: Box<dyn Pattern>,
    offset: [i32; 3],
    buffers: Buffers<SectionContent>,
}

impl Pattern for Shifted {
    fn reach(&self) -> Reach {
        let distance = self.offset.map(i32::unsigned_abs).into_iter().max();
        // The old block itself is read where the pattern keeps it.
        self.pattern.reach().moved(distance.unwrap_or(0))
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let from = self.offset.map(|d| coordinates(|own| own + d));
        let sources = Source::straight(from);
        let make = || SectionContent::keep(0);
        self.buffers.lend(make, |buffer| {
            for_sources(&sources, set, |step, part| {
                let mut asked = BlockSet::EMPTY;
                let steps = [step.x, step.y, step.z];
                let inside = std::array::from_fn(|axis| self.offset[axis] - steps[axis] * 16);
                asked.unite_moved(part, inside);
                let there = at.offset(steps);
                let from = |block| place(&sources, block);
                let source = (there, old);
                copy_pattern(&*self.pattern, source, &asked, part, from, buffer, new);
            });
        });
    }
}
