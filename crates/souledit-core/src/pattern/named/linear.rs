//! `#linear`: the choices in turn, counted by the position in the edit's box.

use super::super::choices::{Choices, Choose, Pick, Picks};
use crate::common::pos::{BlockBox, SectionPos};
use crate::common::section::BlockSet;
use crate::parse::{Named, ParseError, ParseErrorKind, Reader};
use crate::pattern::{PatternPlan, shares};

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#linear"],
    usage: "[pattern,pattern]",
    example: "#linear[stone,dirt]",
    text: "pattern-mask.pattern.linear",
    parse: |reader| {
        let (cycle, choices, looks) = cycle(reader)?;
        let area = reader.context().area;
        let pick = InTurn { cycle, area };
        let choose = Choose { pick, choices };
        Ok(PatternPlan::looking(Box::new(choose), looks))
    },
};

/// The most blocks a cycle has before it starts again.
const MAX_CYCLE: u32 = 10_000;

/// Reads a list whose shares are repetitions. Answers the places of the choices in turn.
pub(super) fn cycle(reader: &mut Reader<'_>) -> Result<(Vec<u16>, Choices, u64), ParseError> {
    let start = reader.at();
    let shares = reader.bracket(shares)?;
    let mut repeats = Vec::with_capacity(shares.len());
    let mut total = 0_u32;
    let mut looks = 0_u64;
    let mut parts = Vec::with_capacity(shares.len());
    for part in shares {
        let error = |kind| ParseError {
            at: part.at.clone(),
            kind,
        };
        if part.weight.fract() != 0.0 {
            return Err(error(ParseErrorKind::NoWholeNumber));
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "whole, and the parser limits shares to 1 to 1,000,000,000"
        )]
        let repeat = part.weight as u32;
        total = total.saturating_add(repeat);
        if total > MAX_CYCLE {
            return Err(error(ParseErrorKind::LongCycle(MAX_CYCLE)));
        }
        repeats.push(repeat);
        looks = looks.saturating_add(part.plan.looks());
        parts.push(part.plan.into_part(reader.context()));
    }
    reader.check_looks(start, looks)?;
    let (choices, places) = Choices::new(parts);
    let cycle = repeats.into_iter().zip(places);
    let cycle = cycle.flat_map(|(n, place)| std::iter::repeat_n(place, n as usize));
    Ok((cycle.collect(), choices, looks))
}

#[derive(Debug)]
struct InTurn {
    cycle: Vec<u16>,
    area: BlockBox,
}

impl Pick for InTurn {
    fn pick(&self, at: SectionPos, set: &BlockSet, picks: &mut Picks) {
        let length = i64::try_from(self.cycle.len()).unwrap_or(1).max(1);
        let start = self.area.min();
        let [width, _, depth] = self.area.size().map(|n| i64::from(n) % length);
        let place = |at: i32, start: i32| (i64::from(at) - i64::from(start)).rem_euclid(length);
        for (row, first) in set.rows(at) {
            let layer = (place(first.y, start.y) * depth + place(first.z, start.z)) % length;
            let count = (layer * width + place(first.x, start.x)) % length;
            let from = usize::try_from(count).unwrap_or(0);
            let choices = self.cycle.iter().cycle().skip(from);
            for (pick, choice) in picks[row..row + 16].iter_mut().zip(choices) {
                *pick = *choice;
            }
        }
    }
}
