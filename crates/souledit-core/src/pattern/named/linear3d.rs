//! `#linear3d`: the choices in diagonal stripes through all three axes.

use super::super::choices::{Choose, Pick, Picks};
use super::linear::cycle;
use crate::common::coordinates::Coordinates;
use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::parse::{Named, ParseError, Reader};
use crate::pattern::PatternPlan;

/// The range of a scale.
pub(crate) const SCALES: std::ops::RangeInclusive<f64> = 0.01..=1_000_000.0;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#linear3d", "#l3d"],
    usage: "[pattern,pattern][sx=1][sy=1][sz=1]",
    example: "#linear3d[stone,dirt][2][2][2]",
    text: "pattern-mask.pattern.linear3d",
    parse: |reader| stripes(reader, [0, 1, 2]),
};

/// Reads a list and a scale for each of the axes that count.
pub(super) fn stripes<const N: usize>(
    reader: &mut Reader<'_>,
    axes: [usize; N],
) -> Result<PatternPlan, ParseError> {
    let (cycle, choices, looks) = cycle(reader)?;
    let mut scales = [1.0; 3];
    for axis in axes {
        match reader.optional_bracket(|r| r.number(SCALES))? {
            Some(given) => scales[axis] = given,
            None => break,
        }
    }
    let mut coordinates = reader.context().coordinates();
    for axis in (0..3).filter(|axis| !axes.contains(axis)) {
        coordinates.hidden[axis] = true;
    }
    let pick = striped(coordinates, cycle, scales);
    let choose = Choose { pick, choices };
    Ok(PatternPlan::looking(Box::new(choose), looks))
}

/// The rule that takes the places of a cycle in diagonal stripes.
pub(crate) const fn striped(
    coordinates: Coordinates,
    cycle: Vec<u16>,
    scales: [f64; 3],
) -> impl Pick + use<> {
    Stripes {
        cycle,
        scales,
        coordinates,
    }
}

#[derive(Debug)]
struct Stripes {
    cycle: Vec<u16>,
    /// For x, y and z.
    scales: [f64; 3],
    coordinates: Coordinates,
}

impl Pick for Stripes {
    fn pick(&self, at: SectionPos, set: &BlockSet, picks: &mut Picks) {
        let length = self.cycle.len();
        // The steps along each axis, within the cycle.
        let steps = |axis: usize, all: [i32; 16]| {
            all.map(|own| {
                #[allow(
                    clippy::cast_possible_truncation,
                    reason = "at most a coordinate divided by the smallest scale"
                )]
                let stripe = (f64::from(own) / self.scales[axis]).floor() as i64;
                let length = i64::try_from(length).unwrap_or(1).max(1);
                usize::try_from(stripe.rem_euclid(length)).unwrap_or(0)
            })
        };
        let [xs, ys, zs] = self.coordinates.of(at);
        let (xs, ys, zs) = (steps(0, xs), steps(1, ys), steps(2, zs));
        for (row, _) in set.rows(at) {
            let row_steps = ys[row >> 8] + zs[row >> 4 & 15];
            for (pick, x) in picks[row..row + 16].iter_mut().zip(xs) {
                *pick = self.cycle[(row_steps + x) % length];
            }
        }
    }
}
