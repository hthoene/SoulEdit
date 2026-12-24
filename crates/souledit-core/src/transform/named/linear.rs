//! `#linear`: takes transforms in turn, as the pattern of that name its choices.

use std::sync::Arc;

use crate::parse::{Named, ParseError, Reader};
use crate::pattern::named::{in_turn, repeats};
use crate::transform::grammar::choices;
use crate::transform::{Step, TransformPlan};

pub const NAMED: Named<TransformPlan> = Named {
    names: &["#linear"],
    usage: "[transform,transform][transform]",
    example: "#linear[#offset[0][1][0],#offset[0][0][0]]",
    text: "transform.linear",
    parse: |reader| {
        let (cycle, steps) = cycle(reader)?;
        let pick = in_turn(reader.context(), cycle);
        Ok(TransformPlan(Step::Choice(Arc::new(pick), steps)))
    },
};

/// Reads a list whose shares are repetitions. Answers the numbers of the choices in turn.
pub(super) fn cycle(reader: &mut Reader<'_>) -> Result<(Vec<u16>, Arc<[Step]>), ParseError> {
    let (steps, shares) = reader.bracket(choices)?;
    let repeats = repeats(shares.iter().map(|(share, at)| (*share, at)))?;
    let cycle = repeats.into_iter().zip(0..);
    let cycle = cycle.flat_map(|(repeat, number)| std::iter::repeat_n(number, repeat));
    Ok((cycle.collect(), steps.into()))
}
