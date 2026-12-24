//! Reads patterns: choices with commas between them, each with a share if it has one.

use std::ops::Range;

use super::{Pattern, PatternPlan, block, named};
use crate::common::state::Block;
use crate::parse::{self, Context, ParseError, ParseErrorKind, Reader, Suggestions};

/// The range of a share.
const SHARES: std::ops::RangeInclusive<f64> = 0.000_001..=1e9;

/// Reads a pattern for one edit.
pub fn parse(text: &str, context: &Context) -> Result<Box<dyn Pattern>, ParseError> {
    let pattern = parse::whole(text, context, pattern)?.into_pattern(context);
    parse::check_reach(text, pattern.reach())?;
    Ok(pattern)
}

/// What can be typed at the end of the beginning of a pattern.
pub fn suggest(text: &str, context: &Context) -> Suggestions {
    parse::suggest(text, context, pattern)
}

/// One choice of a list.
#[derive(Debug)]
pub(crate) struct Share {
    pub plan: PatternPlan,
    pub weight: f64,
    /// The choice in the text.
    pub at: Range<usize>,
}

/// Reads a pattern up to the end or to a closing bracket.
pub(crate) fn pattern(reader: &mut Reader<'_>) -> Result<PatternPlan, ParseError> {
    let start = reader.at();
    let shares = shares(reader)?.into_iter();
    let plan = PatternPlan::mix(shares.map(|s| (s.plan, s.weight)).collect());
    reader.check_looks(start, plan.looks())?;
    Ok(plan)
}

/// Reads a pattern that is asked for other places than those it fills. No whole builds can stand in it.
pub(crate) fn elsewhere(reader: &mut Reader<'_>) -> Result<PatternPlan, ParseError> {
    reader.context().elsewhere(|| pattern(reader))
}

/// Reads the choices one by one, for patterns with a rule of their own to pick one.
pub(crate) fn shares(reader: &mut Reader<'_>) -> Result<Vec<Share>, ParseError> {
    reader.nested(|reader| {
        let mut shares = Vec::new();
        loop {
            let start = reader.at();
            let given = share(reader)?;
            let given_at = start..reader.at();
            let plan = element(reader)?;
            shares.push(Share {
                plan,
                weight: given.unwrap_or(1.0),
                at: start..reader.at(),
            });
            reader.skip_spaces();
            if !reader.eat(",") {
                if let (Some(share), [_]) = (given, &shares[..]) {
                    return Err(ParseError {
                        at: given_at,
                        kind: ParseErrorKind::SingleShare(share),
                    });
                }
                return Ok(shares);
            }
            reader.skip_spaces();
        }
    })
}

/// Reads `70%` if it comes next.
pub(crate) fn share(reader: &mut Reader<'_>) -> Result<Option<f64>, ParseError> {
    let start = reader.at();
    let number = reader.word(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'));
    let share = !number.text.is_empty() && reader.peek() == Some('%');
    reader.back_to(start);
    if !share {
        return Ok(None);
    }
    let share = reader.number(SHARES)?;
    reader.expect('%')?;
    Ok(Some(share))
}

fn element(reader: &mut Reader<'_>) -> Result<PatternPlan, ParseError> {
    if reader.peek() == Some('[') {
        return reader.bracket(pattern);
    }
    if reader.eat("##") {
        let any = reader.eat("*");
        let table = &reader.context().states;
        let start = reader.at();
        let blocks: Vec<_> = reader.tag()?.iter().map(|&id| table.block(id)).collect();
        for block in &blocks {
            block::check_allowed(reader, start, block.default_state())?;
        }
        return Ok(if any {
            let numbers = blocks.into_iter().flat_map(Block::states);
            PatternPlan::states(numbers.filter_map(|n| table.state(n)))
        } else {
            PatternPlan::states(blocks.into_iter().map(Block::default_state))
        });
    }
    match reader.named(named::ALL, ParseErrorKind::UnknownPattern) {
        Some(plan) => plan,
        None => block::block(reader),
    }
}
