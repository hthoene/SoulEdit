//! `#fullcopy`: a whole build at each block that would change. The pattern only leaves a stamp there;
//! what becomes of it is in `op::stamped`.

use std::sync::PoisonError;

use crate::common::state::StateId;
use crate::op::Stamp;
use crate::parse::{Named, ParseErrorKind, Reader};
use crate::pattern::PatternPlan;

/// The names of the clipboard, which no schematic can have.
const CLIPBOARD: [&str; 2] = ["#copy", "#clipboard"];

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#fullcopy"],
    usage: "[schematic|folder|address|#copy][rotate=false][flip=false]",
    example: "#fullcopy",
    text: "pattern-mask.pattern.full-copy",
    parse: |reader| {
        let start = reader.at();
        let name = reader.optional_bracket(|reader| {
            // A web address may have commas, and ends where the bracket does.
            let begins = reader.rest().split(['[', ']', ',']).next();
            let is_address = begins.is_some_and(|name| name.contains("://"));
            let name = reader.word(|c| !matches!(c, '[' | ']') && (is_address || c != ','));
            reader.offer(name.at.start, |_, texts| texts.push(CLIPBOARD[0].to_owned()));
            if name.text.trim().is_empty() {
                return Err(name.error(ParseErrorKind::NoName));
            }
            Ok(name.text.trim())
        })?;
        let rotate = reader.optional_bracket(Reader::switch)?.unwrap_or(false);
        let flip = reader.optional_bracket(Reader::switch)?.unwrap_or(false);
        let context = reader.context();
        if context.is_elsewhere() {
            return Err(reader.error_since(start, ParseErrorKind::NoBuildsInside));
        }
        let Some(stamps) = &context.stamps else {
            return Err(reader.error_since(start, ParseErrorKind::NoBuildsHere));
        };
        let name = name.filter(|name| !CLIPBOARD.iter().any(|own| own.eq_ignore_ascii_case(name)));
        if name.is_none() && context.captured.clipboard.is_none() {
            return Err(reader.error_since(start, ParseErrorKind::NoClipboard));
        }
        let mut stamps = stamps.lock().unwrap_or_else(PoisonError::into_inner);
        let number = u8::try_from(stamps.len()).ok().and_then(StateId::stamp);
        let state = number.ok_or_else(|| reader.error_since(start, ParseErrorKind::TooComplex))?;
        stamps.push(Stamp {
            from: name.map(|name| context.builds.named(name)),
            rotate,
            flip,
            random: context.random(),
        });
        Ok(PatternPlan::state(state))
    },
};
