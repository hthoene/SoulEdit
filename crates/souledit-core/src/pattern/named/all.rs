//! `#all`: several patterns one after the other. Later ones win where they set the same thing.

use crate::common::buffers::Buffers;
use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::StateId;
use crate::op::Reach;
use crate::parse::Named;
use crate::pattern::gather::copy;
use crate::pattern::{Pattern, PatternPlan, pattern};
use crate::world::OldWorld;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#all"],
    usage: "[pattern][pattern]",
    example: "#all[stone][$plains]",
    text: "pattern-mask.pattern.all",
    parse: |reader| {
        let start = reader.at();
        let mut plans = vec![reader.bracket(pattern)?];
        while let Some(plan) = reader.optional_bracket(pattern)? {
            plans.push(plan);
        }
        let looks = plans.iter().map(PatternPlan::looks);
        let looks = looks.fold(0, u64::saturating_add);
        reader.check_looks(start, looks)?;
        let patterns = plans.into_iter();
        let all = All {
            patterns: patterns
                .map(|plan| plan.into_pattern(reader.context()))
                .collect(),
            buffers: Buffers::default(),
        };
        Ok(PatternPlan::looking(Box::new(all), looks))
    },
};

#[derive(Debug)]
struct All {
    patterns: Vec<Box<dyn Pattern>>,
    buffers: Buffers<SectionContent>,
}

impl Pattern for All {
    fn reach(&self) -> Reach {
        let reaches = self.patterns.iter().map(|pattern| pattern.reach());
        reaches.fold(Reach::NONE, Reach::and)
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        self.buffers.lend(
            || SectionContent::keep(0),
            |buffer| {
                for pattern in &self.patterns {
                    buffer.reset(at.y);
                    pattern.fill(at, old, set, buffer);
                    if !new.block_entities.is_empty() {
                        let replaced = buffer.blocks.blocks_where(|state| state != StateId::KEEP);
                        let is_gone = |block| set.contains(block) && replaced.contains(block);
                        new.block_entities.retain(|entity| !is_gone(entity.block));
                    }
                    copy(buffer, set, |block| block, new);
                }
            },
        );
    }
}
