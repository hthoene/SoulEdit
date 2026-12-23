//! `#linear3d`: the choices in diagonal stripes through all three axes.

use super::super::choices::{Choose, Pick, Picks};
use super::linear::cycle;
use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::parse::Named;
use crate::pattern::PatternPlan;

/// The range of a scale.
const SCALES: std::ops::RangeInclusive<f64> = 0.01..=1_000_000.0;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#linear3d", "#l3d"],
    usage: "[pattern,pattern][sx=1][sy=1][sz=1]",
    example: "#linear3d[stone,dirt][2][2][2]",
    text: "pattern-mask.pattern.linear3d",
    parse: |reader| {
        let (cycle, choices, looks) = cycle(reader)?;
        let mut scales = [1.0; 3];
        for scale in &mut scales {
            match reader.optional_bracket(|r| r.number(SCALES))? {
                Some(given) => *scale = given,
                None => break,
            }
        }
        let pick = Stripes { cycle, scales };
        let choose = Choose { pick, choices };
        Ok(PatternPlan::looking(Box::new(choose), looks))
    },
};

#[derive(Debug)]
struct Stripes {
    cycle: Vec<u16>,
    /// For x, y and z.
    scales: [f64; 3],
}

impl Pick for Stripes {
    fn pick(&self, at: SectionPos, set: &BlockSet, picks: &mut Picks) {
        let length = self.cycle.len();
        let corner = at.bounds().min();
        let [sx, sy, sz] = self.scales;
        // The steps along each axis, within the cycle.
        let steps = |corner: i32, scale: f64| -> [usize; 16] {
            let mut steps = [0; 16];
            for (step, own) in steps.iter_mut().zip(0..) {
                #[allow(
                    clippy::cast_possible_truncation,
                    reason = "at most a coordinate divided by the smallest scale"
                )]
                let stripe = (f64::from(corner + own) / scale).floor() as i64;
                let length = i64::try_from(length).unwrap_or(1).max(1);
                *step = usize::try_from(stripe.rem_euclid(length)).unwrap_or(0);
            }
            steps
        };
        let (xs, ys, zs) = (
            steps(corner.x, sx),
            steps(corner.y, sy),
            steps(corner.z, sz),
        );
        for (row, _) in set.rows(at) {
            let row_steps = ys[row >> 8] + zs[row >> 4 & 15];
            for (pick, x) in picks[row..row + 16].iter_mut().zip(xs) {
                *pick = self.cycle[(row_steps + x) % length];
            }
        }
    }
}
