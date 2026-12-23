//! `%50`: a random share of the blocks, decided for each position and edit.

use crate::common::pos::SectionPos;
use crate::common::random::PositionRandom;
use crate::common::section::BlockSet;
use crate::mask::{Mask, MaskPlan};
use crate::op::Reach;
use crate::parse::Named;
use crate::world::OldWorld;

/// One more than the largest random number.
const RANGE: f64 = 4_294_967_296.0;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["%"],
    usage: "percent",
    example: "%50",
    text: "pattern-mask.mask.random",
    parse: |reader| {
        let percent = reader.number(0.0..=100.0)?;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "between 0 and the range"
        )]
        let below = (percent / 100.0 * RANGE).round() as u64;
        let random = reader.context().random();
        Ok(MaskPlan::other(Share { random, below }))
    },
};

#[derive(Debug)]
struct Share {
    random: PositionRandom,
    below: u64,
}

impl Mask for Share {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn retain(&self, at: SectionPos, _: &dyn OldWorld, set: &mut BlockSet) {
        let mut words = [0; 64];
        self.random.for_rows(at, set, |row, random| {
            let bits = random.iter().rev().fold(0, |bits, &random| {
                bits << 1 | u64::from(u64::from(random) < self.below)
            });
            words[row / 64] |= bits << (row % 64);
        });
        set.intersect(&BlockSet::from_words(words));
    }
}
