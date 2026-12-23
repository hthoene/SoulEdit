//! `#buffer`: changes each block only once until the brush or tool is bound again.

use crate::common::marks::Layer;
use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::op::Reach;
use crate::parse::{Named, ParseError, Reader};
use crate::pattern::{Pattern, PatternPlan, pattern};
use crate::world::OldWorld;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#buffer"],
    usage: "[pattern]",
    example: "#buffer[stone]",
    text: "pattern-mask.pattern.buffer",
    parse: |reader| once(reader, Per::Block),
};

/// What changes only once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Per {
    Block,
    Column,
}

/// Reads a pattern that is only asked for what it has not changed yet. Where nobody remembers that,
/// as in a command, it is the pattern itself.
pub(super) fn once(reader: &mut Reader<'_>, per: Per) -> Result<PatternPlan, ParseError> {
    let layer = reader.context().layer();
    let plan = reader.bracket(pattern)?;
    let Some(layer) = layer else {
        return Ok(plan);
    };
    let looks = plan.looks();
    let once = Once {
        pattern: plan.into_pattern(reader.context()),
        layer,
        per,
    };
    Ok(PatternPlan::looking(Box::new(once), looks))
}

#[derive(Debug)]
struct Once {
    pattern: Box<dyn Pattern>,
    layer: Layer,
    per: Per,
}

impl Pattern for Once {
    fn reach(&self) -> Reach {
        self.pattern.reach()
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let open = match self.per {
            Per::Block => self.layer.mark(at, set),
            Per::Column => {
                // The lowest layer of the section at height 0 stands for the columns.
                let words = set.words().as_chunks::<4>().0;
                let mut columns = [0; 64];
                for layer in words {
                    for (all, word) in columns.iter_mut().zip(layer) {
                        *all |= word;
                    }
                }
                let ground = SectionPos::new(at.x, 0, at.z);
                let open = self.layer.mark(ground, &BlockSet::from_words(columns));
                let columns = open.words();
                let mut open = BlockSet::from_words(std::array::from_fn(|word| columns[word % 4]));
                open.intersect(set);
                open
            }
        };
        if !open.is_empty() {
            self.pattern.fill(at, old, &open, new);
        }
    }
}
