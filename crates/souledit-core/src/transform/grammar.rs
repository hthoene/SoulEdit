//! Reads transforms: choices with commas between them, each with a share if it has one, and `&` between
//! those that come one after the other.

use std::sync::Arc;

use super::{Step, TransformPlan, named};
use crate::parse::{self, Context, ParseError, ParseErrorKind, Reader, Suggestions};
use crate::pattern::choices::Random;
use crate::pattern::share;

/// As many transforms a text has at most. Each keeps changes for the next one.
const MOST: usize = 16;

/// Reads transforms for one edit. They turn and scale around the origin of the context.
pub fn parse(text: &str, context: &Context) -> Result<TransformPlan, ParseError> {
    let plan = parse::whole(text, context, transform)?;
    if plan.0.count() > MOST {
        return Err(ParseError {
            at: 0..text.len(),
            kind: ParseErrorKind::TooComplex,
        });
    }
    Ok(plan)
}

/// What can be typed at the end of the beginning of a transform.
pub fn suggest(text: &str, context: &Context) -> Suggestions {
    parse::suggest(text, context, transform)
}

/// Reads up to the end or to a closing bracket.
pub(super) fn transform(reader: &mut Reader<'_>) -> Result<TransformPlan, ParseError> {
    let (mut steps, shares) = choices(reader)?;
    if steps.len() == 1 {
        return steps
            .pop()
            .map(TransformPlan)
            .ok_or_else(|| missing(reader));
    }
    let places: Vec<_> = (0..=u16::MAX).take(steps.len()).collect();
    let shares: Vec<_> = shares.into_iter().map(|(share, _)| share).collect();
    let pick = Random::new(&shares, &places, reader.context().random());
    Ok(TransformPlan(Step::Choice(Arc::new(pick), steps.into())))
}

/// A share of a list and its choice in the text.
pub(super) type Share = (f64, std::ops::Range<usize>);

/// Reads the choices one by one.
pub(super) fn choices(reader: &mut Reader<'_>) -> Result<(Vec<Step>, Vec<Share>), ParseError> {
    reader.nested(|reader| {
        let (mut steps, mut shares) = (Vec::new(), Vec::new());
        loop {
            let start = reader.at();
            let given = share(reader)?;
            let given_at = start..reader.at();
            steps.push(in_turn(reader)?);
            shares.push((given.unwrap_or(1.0), start..reader.at()));
            reader.skip_spaces();
            if !reader.eat(",") {
                if given.is_some() && steps.len() == 1 {
                    return Err(ParseError {
                        at: given_at,
                        kind: ParseErrorKind::LonelyTransform,
                    });
                }
                return Ok((steps, shares));
            }
            reader.skip_spaces();
        }
    })
}

/// Reads those joined by `&`.
fn in_turn(reader: &mut Reader<'_>) -> Result<Step, ParseError> {
    let mut plan = element(reader)?;
    loop {
        let end = reader.at();
        reader.skip_spaces();
        if !reader.eat("&") {
            reader.back_to(end);
            return Ok(plan.0);
        }
        reader.skip_spaces();
        plan = plan.then(element(reader)?);
    }
}

fn missing(reader: &Reader<'_>) -> ParseError {
    reader.error_here(ParseErrorKind::NoTransform)
}

fn element(reader: &mut Reader<'_>) -> Result<TransformPlan, ParseError> {
    if reader.peek() == Some('[') {
        return reader.bracket(transform);
    }
    let start = reader.at();
    reader.eat("#");
    let word = reader.word(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
    reader.offer_own(start, named::ALL);
    let name = format!("#{}", word.lower());
    if reader.at() == start || word.at.start == start {
        reader.back_to(start);
        return Err(missing(reader));
    }
    let known = named::ALL
        .iter()
        .find(|named| named.names.contains(&&*name));
    let known = known
        .ok_or_else(|| reader.error_since(start, ParseErrorKind::UnknownTransform(name.clone())))?;
    let plan = (known.parse)(reader)?;
    // What stands behind the arguments comes after it.
    let next = reader.optional_bracket(transform)?;
    Ok(match next {
        Some(next) => plan.then(next),
        None => plan,
    })
}
