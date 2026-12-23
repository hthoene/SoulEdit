//! Picks from a list by a smooth noise, so that neighbours mostly get the same choice.

use super::choices::{Choices, Choose, Pick, Picks};
use super::{PatternPlan, shares};
use crate::common::noise_field::{Noise, NoiseField};
use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::parse::{ParseError, Reader};

/// Reads the scale and the list of a pattern with this noise.
pub(super) fn by_noise(reader: &mut Reader<'_>, noise: Noise) -> Result<PatternPlan, ParseError> {
    let field = NoiseField::read(reader, noise)?;
    let start = reader.at();
    let shares = reader.bracket(shares)?;
    let mut looks = 0_u64;
    let (mut parts, mut limits) = (Vec::new(), Vec::new());
    let whole: f64 = shares.iter().map(|share| share.weight).sum();
    let mut sum = 0.0;
    for share in shares {
        looks = looks.saturating_add(share.plan.looks());
        for (part, own) in share.plan.into_parts(reader.context()) {
            sum += own * share.weight / whole;
            limits.push(noise.limit(sum));
            parts.push(part);
        }
    }
    reader.check_looks(start, looks)?;
    // The last choice takes all that is left.
    limits.pop();
    let (choices, places) = Choices::new(parts);
    let pick = ByNoise {
        field,
        limits,
        places,
    };
    let choose = Choose { pick, choices };
    Ok(PatternPlan::looking(Box::new(choose), looks))
}

#[derive(Debug)]
struct ByNoise {
    field: NoiseField,
    /// The value from which on the choice after each one is taken.
    limits: Vec<f64>,
    places: Vec<u16>,
}

impl Pick for ByNoise {
    fn pick(&self, at: SectionPos, set: &BlockSet, picks: &mut Picks) {
        self.field.for_rows(at, set, |row, values| {
            for (pick, value) in picks[row..row + 16].iter_mut().zip(values) {
                *pick = self.places[self.limits.partition_point(|limit| limit <= value)];
            }
        });
    }
}
