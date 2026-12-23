//! `=35`: the block whose old number an expression over the coordinates gives.

use std::sync::Arc;

use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::{OldNumbers, StateId, StateSet};
use crate::expr::Formula;
use crate::op::Reach;
use crate::parse::Named;
use crate::pattern::{Pattern, PatternPlan};
use crate::world::OldWorld;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["="],
    usage: "expression",
    example: "=y%2<1?1:3",
    text: "pattern-mask.pattern.expression",
    parse: |reader| {
        let context = reader.context();
        let formula = Formula::read(reader, &[("data", 0.0)])?;
        Ok(PatternPlan::other(Numbered {
            formula,
            numbers: context.old_numbers(),
            forbidden: context.forbidden.clone(),
        }))
    },
};

#[derive(Debug)]
struct Numbered {
    formula: Formula,
    numbers: Arc<OldNumbers>,
    forbidden: StateSet,
}

impl Numbered {
    /// The state for the value of the expression and its variable `data`; `None` keeps the block.
    fn state(&self, number: f64, data: f64) -> Option<StateId> {
        let number = Some(number.floor()).filter(|n| (0.0..256.0).contains(n))?;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked to fit, or a cast that stops at its limits"
        )]
        let state = self.numbers.state(number as u8, data as u8)?;
        (!self.forbidden.contains(state)).then_some(state)
    }
}

impl Pattern for Numbered {
    fn reach(&self) -> Reach {
        self.formula.reach()
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        // Most formulas give the same few blocks over and over.
        let mut last = ([f64::NAN.to_bits(); 2], None);
        self.formula.each(at, old, set, |block, value, variables| {
            let wanted = [value, variables[3]].map(f64::to_bits);
            if wanted != last.0 {
                last = (wanted, self.state(value, variables[3]));
            }
            if let Some(state) = last.1 {
                new.blocks.set(block, state);
            }
        });
    }
}
