//! `=y<64`: the blocks for which an expression over their coordinates is above 0.

use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::common::shared::Failure;
use crate::expr::Formula;
use crate::mask::{Mask, MaskPlan};
use crate::op::Reach;
use crate::parse::Named;
use crate::world::OldWorld;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["="],
    usage: "expression",
    example: "=x^2+z^2<100",
    text: "pattern-mask.mask.expression",
    parse: |reader| Formula::read(reader, &[]).map(|formula| MaskPlan::other(Matches(formula))),
};

#[derive(Debug)]
struct Matches(Formula);

impl Mask for Matches {
    fn reach(&self) -> Reach {
        self.0.reach()
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        self.0.retain(at, old, set);
    }

    fn failure(&self) -> Option<&Failure> {
        self.0.failure()
    }
}
