//! `{[min][max]`: blocks this far from the clicked block or from the place where the sender builds.

use crate::common::pos::{BlockIndex, BlockPos, SectionPos};
use crate::common::section::BlockSet;
use crate::mask::{Mask, MaskPlan};
use crate::op::Reach;
use crate::parse::Named;
use crate::world::OldWorld;

/// The largest distance, the width of the world.
const FURTHEST: f64 = 60_000_000.0;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["{"],
    usage: "[min][max]",
    example: "{[2][8]",
    text: "pattern-mask.mask.distance",
    parse: |reader| {
        let origin = reader.origin()?;
        let mut squared = || {
            let distance = reader.bracket(|r| r.number(0.0..=FURTHEST))?;
            Ok(distance * distance)
        };
        Ok(MaskPlan::other(Between {
            origin,
            min: squared()?,
            max: squared()?,
        }))
    },
};

#[derive(Debug)]
struct Between {
    origin: BlockPos,
    /// Both squared.
    min: f64,
    max: f64,
}

impl Mask for Between {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn retain(&self, at: SectionPos, _: &dyn OldWorld, set: &mut BlockSet) {
        let asked = set.clone();
        let squared = |at: i32, origin: i32| (f64::from(at) - f64::from(origin)).powi(2);
        for (row, first) in asked.rows(at) {
            let beside = squared(first.y, self.origin.y) + squared(first.z, self.origin.z);
            let found = (0..16).fold(0, |found, x| {
                let distance = beside + squared(first.x + x, self.origin.x);
                found | u16::from(self.min <= distance && distance <= self.max) << x
            });
            if let Some(first) = BlockIndex::new(row) {
                set.set_row(first, asked.row(first) & found);
            }
        }
    }
}
