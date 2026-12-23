//! Reads masks. A comma means "or", a space or `&` means "and"; "or" binds tighter, and a prefix
//! applies to everything after it up to the end of its term.

use super::{Mask, MaskPlan, named};
use crate::common::state::{Direction, StateSet};
use crate::parse::{self, Context, Held, ParseError, ParseErrorKind, Reader, Suggestions};

pub(super) const SIDES: &[Direction] = &[
    Direction::North,
    Direction::South,
    Direction::West,
    Direction::East,
];

/// The most neighbours a count may name; more than there are, as builders write it.
const MOST_NEIGHBORS: i32 = 8;

/// Reads a mask for one edit.
pub fn parse(text: &str, context: &Context) -> Result<Box<dyn Mask>, ParseError> {
    parse_plan(text, context).map(|plan| plan.into_mask(&context.states))
}

/// Reads a mask that is going to be joined with others of the same edit: with
/// [`MaskPlan::all`] they are asked at once where possible.
pub fn parse_plan(text: &str, context: &Context) -> Result<MaskPlan, ParseError> {
    let plan = parse::whole(text, context, mask)?;
    parse::check_reach(text, plan.reach())?;
    Ok(plan)
}

/// What can be typed at the end of the beginning of a mask.
pub fn suggest(text: &str, context: &Context) -> Suggestions {
    parse::suggest(text, context, mask)
}

/// Reads a list of biomes and tags of biomes, which here need no `$`: `plains,#is_forest`. Any
/// other mask will do too.
pub fn parse_with_biomes(text: &str, context: &Context) -> Result<MaskPlan, ParseError> {
    parse::whole(text, context, biomes).or_else(|error| match parse_plan(text, context) {
        // What gets further in the text is more likely to be meant.
        Err(other) if other.at.start <= error.at.start => Err(error),
        plan => plan,
    })
}

/// What can be typed at the end of the beginning of such a mask.
pub fn suggest_with_biomes(text: &str, context: &Context) -> Suggestions {
    let found = parse::suggest(text, context, biomes);
    if found.texts.is_empty() {
        suggest(text, context)
    } else {
        found
    }
}

fn biomes(reader: &mut Reader<'_>) -> Result<MaskPlan, ParseError> {
    let mut all = Vec::new();
    loop {
        reader.skip_spaces();
        if reader.eat("#") {
            all.extend_from_slice(reader.biome_tag()?);
        } else {
            reader.eat("$");
            all.push(reader.biome()?);
        }
        reader.skip_spaces();
        if !reader.eat(",") {
            return Ok(MaskPlan::other(named::InBiomes(all)));
        }
    }
}

/// Reads a mask up to the end or to a closing bracket.
pub(crate) fn mask(reader: &mut Reader<'_>) -> Result<MaskPlan, ParseError> {
    reader.nested(|reader| {
        let start = reader.at();
        let mut terms = vec![term(reader)?];
        loop {
            let before = reader.at();
            reader.skip_spaces();
            let and = reader.eat("&");
            if and {
                reader.skip_spaces();
            } else if matches!(reader.peek(), None | Some(']')) {
                let plan = MaskPlan::all(terms, &reader.context().states);
                reader.check_looks(start, plan.looks())?;
                return Ok(plan);
            } else if reader.at() == before {
                // Something stuck to the end of a term.
                return Err(match reader.peek() {
                    Some(c) => reader.error_here(ParseErrorKind::Unexpected(c)),
                    None => reader.error_here(ParseErrorKind::NoMask),
                });
            }
            terms.push(term(reader)?);
        }
    })
}

/// Parts with commas between them.
fn term(reader: &mut Reader<'_>) -> Result<MaskPlan, ParseError> {
    let mut parts = Vec::new();
    loop {
        let limited = part(reader, &mut parts)?;
        let before = reader.at();
        reader.skip_spaces();
        if !limited || !reader.eat(",") {
            // The space may be an "and".
            reader.back_to(before);
            return Ok(MaskPlan::any(parts, &reader.context().states));
        }
        reader.skip_spaces();
    }
}

/// Reads one part and answers whether more can follow: a prefix without a bracket has taken all
/// the rest of the term.
fn part(reader: &mut Reader<'_>, parts: &mut Vec<MaskPlan>) -> Result<bool, ParseError> {
    let start = reader.at();
    let Some(prefix) = ['!', '>', '<', '~', '|']
        .into_iter()
        .find(|c| reader.eat(c.encode_utf8(&mut [0; 4])))
    else {
        parts.push(atom(reader)?);
        return Ok(true);
    };
    reader.skip_spaces();
    let limited = reader.peek() == Some('[');
    let inner = if limited {
        reader.bracket(mask)?
    } else {
        reader.nested(term)?
    };
    let table = &reader.context().states;
    let count = |reader: &mut Reader<'_>| {
        // Behind a term without brackets there is no place for numbers.
        let bound = |reader: &mut Reader<'_>, least| {
            let number = |r: &mut Reader<'_>| r.integer(least..=MOST_NEIGHBORS);
            let read = limited.then(|| reader.optional_bracket(number));
            read.transpose().map(Option::flatten)
        };
        let min = bound(reader, 0)?.unwrap_or(1);
        let max = bound(reader, min)?.unwrap_or(MOST_NEIGHBORS);
        let [min, max] = [min, max].map(|n| u8::try_from(n).unwrap_or(u8::MAX));
        Ok(min..=max)
    };
    let plan = match prefix {
        '!' => inner.not(table),
        '>' => inner.neighbors(&[Direction::Down], 1..=1, table),
        '<' => inner.neighbors(&[Direction::Up], 1..=1, table),
        '~' => inner.neighbors(&Direction::ALL, count(reader)?, table),
        _ => inner.neighbors(SIDES, count(reader)?, table),
    };
    reader.check_looks(start, plan.looks())?;
    parts.push(plan);
    Ok(limited)
}

fn atom(reader: &mut Reader<'_>) -> Result<MaskPlan, ParseError> {
    if reader.peek() == Some('[') {
        return reader.bracket(mask);
    }
    if reader.eat("##") {
        let states = reader.context().states.clone();
        let blocks = reader.tag()?.iter();
        let numbers = blocks.flat_map(|&id| states.block(id).states());
        return Ok(MaskPlan::states(
            numbers.filter_map(|n| states.state(n)).collect(),
        ));
    }
    if let Some(plan) = reader.named(named::ALL, ParseErrorKind::UnknownMask) {
        return plan;
    }
    let word = reader.id();
    reader.offer_blocks(&word);
    reader.offer_names(word.at.start, named::ALL);
    reader.offer_held(&word);
    let table = &reader.context().states;
    match &*word.lower() {
        "" => {
            return Err(reader.error_here(match reader.peek() {
                None | Some(']' | ',' | '&' | ' ') => ParseErrorKind::NoMask,
                Some(c) => ParseErrorKind::Unexpected(c),
            }));
        }
        "true" => return Ok(MaskPlan::everything(table)),
        "false" => return Ok(MaskPlan::nothing()),
        _ => {}
    }
    let held = reader.find_held(&word)?;
    let id = match &held {
        Some((_, content)) => table
            .block_of(content.state)
            .and_then(|block| table.find(block.name()))
            .ok_or_else(|| word.error(ParseErrorKind::UnknownBlock(word.lower())))?,
        None => reader.find_block(&word)?,
    };
    let filter = reader.states(Some(id))?;
    let block = table.block(id);
    if let Some((Held::FirstPosition, content)) = held {
        // The block there has a state; an item stands for the kind of block.
        let state = filter.put_into(block, content.state);
        return Ok(MaskPlan::states(StateSet::from_iter([state])));
    }
    let states = block.states().filter_map(|n| table.state(n));
    let states: StateSet = states.filter(|&s| filter.matches(block, s)).collect();
    Ok(MaskPlan::states(states))
}
