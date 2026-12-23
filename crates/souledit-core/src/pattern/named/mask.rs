//! `#mask`: one of two patterns, depending on a mask.

use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::mask::{self, Mask};
use crate::op::Reach;
use crate::parse::Named;
use crate::pattern::{Pattern, PatternPlan, pattern};
use crate::world::OldWorld;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#mask"],
    usage: "[mask][pattern][pattern]",
    example: "#mask[#air][stone][dirt]",
    text: "pattern-mask.pattern.mask",
    parse: |reader| {
        let start = reader.at();
        let mask = reader.bracket(mask::mask)?;
        let yes = reader.bracket(pattern)?;
        let no = reader.bracket(pattern)?;
        let looks = [mask.looks(), yes.looks(), no.looks()];
        let looks = looks.into_iter().fold(0, u64::saturating_add);
        reader.check_looks(start, looks)?;
        let context = reader.context();
        let either = Either {
            mask: mask.into_mask(&context.states),
            yes: yes.into_pattern(context),
            no: no.into_pattern(context),
        };
        Ok(PatternPlan::looking(Box::new(either), looks))
    },
};

#[derive(Debug)]
struct Either {
    mask: Box<dyn Mask>,
    yes: Box<dyn Pattern>,
    no: Box<dyn Pattern>,
}

impl Pattern for Either {
    fn reach(&self) -> Reach {
        let patterns = self.yes.reach().and(self.no.reach());
        self.mask.reach().and(patterns)
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let mut yes = set.clone();
        self.mask.retain(at, old, &mut yes);
        let mut no = set.clone();
        no.subtract(&yes);
        for (part, pattern) in [(yes, &self.yes), (no, &self.no)] {
            if !part.is_empty() {
                pattern.fill(at, old, &part, new);
            }
        }
    }
}
