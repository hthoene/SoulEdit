//! Reads the names of other plugins in texts: `#caves[3][stone]`, `#my-terrain:caves`.

use std::sync::Arc;

use super::{Asked, ForeignMask, ForeignPattern, Kind};
use crate::mask::MaskPlan;
use crate::parse::{ParseError, ParseErrorKind, Reader, Word};
use crate::pattern::PatternPlan;

/// What a list of names leads to.
pub(crate) trait Plan: Sized {
    const KIND: Kind;

    fn foreign(asked: Asked, reader: &Reader<'_>) -> Self;
}

impl Plan for PatternPlan {
    const KIND: Kind = Kind::Pattern;

    fn foreign(asked: Asked, reader: &Reader<'_>) -> Self {
        let context = reader.context();
        Self::other(ForeignPattern {
            asked,
            states: Arc::clone(&context.states),
            forbidden: context.forbidden.clone(),
        })
    }
}

impl Plan for MaskPlan {
    const KIND: Kind = Kind::Mask;

    fn foreign(asked: Asked, _: &Reader<'_>) -> Self {
        Self::other(ForeignMask(asked))
    }
}

/// Reads one with its arguments. `first` is the word with `#`, which is none of ours or the id of
/// a plugin.
pub(crate) fn read<P: Plan>(
    reader: &mut Reader<'_>,
    first: &Word<'_>,
    unknown: fn(String) -> ParseErrorKind,
) -> Result<P, ParseError> {
    let plugin = first.lower();
    let plugin = plugin.trim_start_matches('#');
    let start = first.at.start;
    let mut name = None;
    if reader.eat(":") {
        let word = reader.word(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
        reader.offer_foreign(start, P::KIND);
        if word.text.is_empty() {
            reader.back_to(first.at.end);
        } else {
            name = Some(word.lower());
        }
    }
    let at = start..reader.at();
    let error = |kind| ParseError {
        at: at.clone(),
        kind,
    };
    let context = reader.context();
    let others = context.foreign.as_ref();
    let found = others.and_then(|others| {
        let entry = match &name {
            Some(name) => others.names.find_of(P::KIND, plugin, name),
            None => others.names.find(P::KIND, plugin),
        };
        entry.map(|entry| (Arc::clone(entry), Arc::clone(&others.world)))
    });
    let Some((entry, world)) = found else {
        let name = name.map(|name| format!(":{name}")).unwrap_or_default();
        return Err(error(unknown(format!("#{plugin}{name}"))));
    };
    let mut arguments = Vec::new();
    while reader.peek() == Some('[') {
        arguments.push(argument(reader)?);
    }
    if !reader.is_asked() {
        let checked = entry.check(&arguments);
        checked.map_err(|fault| ParseError {
            at: start..reader.at(),
            kind: ParseErrorKind::Foreign(fault),
        })?;
    }
    let asked = Asked::new(entry, arguments, world, context);
    Ok(P::foreign(asked, reader))
}

/// Takes what stands in brackets, with all brackets inside.
fn argument(reader: &mut Reader<'_>) -> Result<String, ParseError> {
    reader.expect('[')?;
    let rest = reader.rest();
    let mut depth = 0_usize;
    for (at, c) in rest.char_indices() {
        match (c, depth) {
            ('[', _) => depth += 1,
            (']', 0) => {
                reader.skip(at + 1);
                return Ok(rest[..at].trim().to_owned());
            }
            (']', _) => depth -= 1,
            _ => {}
        }
    }
    reader.skip(rest.len());
    Err(reader.error_here(ParseErrorKind::Expected(']')))
}
