//! `#linear`: the choices in turn, counted by the position in the edit's box.

use std::ops::Range;

use super::super::choices::{Choices, Choose, Pick, Picks};
use crate::common::coordinates::Coordinates;
use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::parse::{Context, Named, ParseError, ParseErrorKind, Reader};
use crate::pattern::{PatternPlan, shares};

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#linear"],
    usage: "[pattern,pattern]",
    example: "#linear[stone,dirt]",
    text: "pattern-mask.pattern.linear",
    parse: |reader| {
        let (cycle, choices, looks) = cycle(reader)?;
        let pick = in_turn(reader.context(), cycle);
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
    let repeats = repeats(shares.iter().map(|share| (share.weight, &share.at)))?;
    let mut looks = 0_u64;
    let mut parts = Vec::with_capacity(shares.len());
    for part in shares {
        looks = looks.saturating_add(part.plan.looks());
        parts.push(part.plan.into_part(reader.context()));
    }
    reader.check_looks(start, looks)?;
    let (choices, places) = Choices::new(parts);
    let cycle = repeats.into_iter().zip(places);
    let cycle = cycle.flat_map(|(n, place)| std::iter::repeat_n(place, n));
    Ok((cycle.collect(), choices, looks))
}

/// How often each choice comes in turn, for the shares of a list and their places in the text.
pub(crate) fn repeats<'a>(
    shares: impl Iterator<Item = (f64, &'a Range<usize>)>,
) -> Result<Vec<usize>, ParseError> {
    let mut total = 0_u32;
    let repeat = |(share, at): (f64, &Range<usize>)| {
        let error = |kind| ParseError {
            at: at.clone(),
            kind,
        };
        if share.fract() != 0.0 {
            return Err(error(ParseErrorKind::NoWholeNumber));
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "whole, and the parser limits shares to 1 to 1,000,000,000"
        )]
        let repeat = share as u32;
        total = total.saturating_add(repeat);
        if total > MAX_CYCLE {
            return Err(error(ParseErrorKind::LongCycle(MAX_CYCLE)));
        }
        Ok(repeat as usize)
    };
    shares.map(repeat).collect()
}

/// The rule that takes the places of a cycle in turn, block by block through the box of the edit.
pub(crate) fn in_turn(context: &Context, cycle: Vec<u16>) -> impl Pick + use<> {
    let (coordinates, start) = (context.coordinates(), context.area.min());
    // Counted from the origin, where there is one.
    let start = match coordinates.origin {
        None => [start.x, start.y, start.z],
        Some(_) => [0; 3],
    };
    InTurn {
        cycle,
        coordinates,
        start,
        size: context.area.size(),
    }
}

#[derive(Debug)]
struct InTurn {
    cycle: Vec<u16>,
    coordinates: Coordinates,
    /// The first block of the box.
    start: [i32; 3],
    size: [u32; 3],
}

impl Pick for InTurn {
    fn pick(&self, at: SectionPos, set: &BlockSet, picks: &mut Picks) {
        let length = i64::try_from(self.cycle.len()).unwrap_or(1).max(1);
        let all = self.coordinates.of(at);
        let hidden = self.coordinates.hidden;
        let size = |axis: usize| {
            let size = if hidden[axis] { 1 } else { self.size[axis] };
            i64::from(size) % length
        };
        let place = |axis: usize, own: usize| {
            if hidden[axis] {
                return 0;
            }
            (i64::from(all[axis][own]) - i64::from(self.start[axis])).rem_euclid(length)
        };
        for (row, _) in set.rows(at) {
            let layer = (place(1, row >> 8) * size(2) + place(2, row >> 4 & 15)) % length;
            let count = (layer * size(0) + place(0, 0)) % length;
            let from = usize::try_from(count).unwrap_or(0);
            if hidden[0] {
                picks[row..row + 16].fill(self.cycle[from]);
                continue;
            }
            let choices = self.cycle.iter().cycle().skip(from);
            for (pick, choice) in picks[row..row + 16].iter_mut().zip(choices) {
                *pick = *choice;
            }
        }
    }
}
