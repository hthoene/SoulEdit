//! `#solidspread`: as `#spread`, but only what is solid; other blocks stay.

use super::spread::spread;
use crate::common::buffers::Buffers;
use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::{Fact, StateSet};
use crate::op::Reach;
use crate::parse::Named;
use crate::pattern::gather::copy;
use crate::pattern::{Pattern, PatternPlan};
use crate::world::OldWorld;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#solidspread"],
    usage: "[dx][dy][dz][pattern]",
    example: "#solidspread[2][1][2][#existing]",
    text: "pattern-mask.pattern.solid-spread",
    parse: |reader| {
        let plan = spread(reader)?;
        let (looks, context) = (plan.looks(), reader.context());
        let solid = OnlySolid {
            pattern: plan.into_pattern(context),
            solid: context.states.with_fact(Fact::Solid).clone(),
            buffers: Buffers::default(),
        };
        Ok(PatternPlan::looking(Box::new(solid), looks))
    },
};

#[derive(Debug)]
struct OnlySolid {
    pattern: Box<dyn Pattern>,
    solid: StateSet,
    buffers: Buffers<SectionContent>,
}

impl Pattern for OnlySolid {
    fn reach(&self) -> Reach {
        self.pattern.reach()
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        self.buffers.lend(
            || SectionContent::keep(0),
            |buffer| {
                buffer.reset(at.y);
                self.pattern.fill(at, old, set, buffer);
                let mut chosen = set.clone();
                buffer.blocks.retain_matching(&mut chosen, &self.solid);
                copy(buffer, &chosen, |block| block, new);
            },
        );
    }
}
