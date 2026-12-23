//! `#simplex`: patches of connected blocks instead of single ones.

use crate::common::noise_field::{Noise, NoiseField};
use crate::common::pos::{BlockIndex, SectionPos};
use crate::common::section::BlockSet;
use crate::mask::{Mask, MaskPlan};
use crate::op::Reach;
use crate::parse::Named;
use crate::world::OldWorld;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#simplex"],
    usage: "[scale=10][min=0][max=100]",
    example: "#simplex[10][0][50]",
    text: "pattern-mask.mask.simplex",
    parse: |reader| {
        const NOISE: Noise = Noise::Simplex;
        let field = NoiseField::read(reader, NOISE)?;
        let mut limits = [0.0, 100.0];
        for limit in &mut limits {
            match reader.optional_bracket(|r| r.number(0.0..=100.0))? {
                Some(given) => *limit = given,
                None => break,
            }
        }
        let [min, max] = limits.map(|percent| NOISE.limit(percent / 100.0));
        Ok(MaskPlan::other(Patches { field, min, max }))
    },
};

#[derive(Debug)]
struct Patches {
    field: NoiseField,
    min: f64,
    max: f64,
}

impl Mask for Patches {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn retain(&self, at: SectionPos, _: &dyn OldWorld, set: &mut BlockSet) {
        let asked = set.clone();
        self.field.for_rows(at, &asked, |row, values| {
            let bit = |(place, &value): (usize, &f64)| {
                u16::from(self.min <= value && value < self.max) << place
            };
            let found = values.iter().enumerate().map(bit).fold(0, |all, one| all | one);
            if let Some(first) = BlockIndex::new(row) {
                set.set_row(first, asked.row(first) & found);
            }
        });
    }
}
