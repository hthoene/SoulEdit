//! `/patterns`: what there is besides plain blocks to put.

use souledit_core::pattern::named::ALL;

use super::listing::{PatternName, list};
use crate::{Command, SoulEdit};
use soulkit::arguments;
use soulkit::command::kind::PAGE;
use soulkit::command::{Optional, Setting};

arguments! {
    struct Input for SoulEdit {
        page: Option<usize> = Setting('p', PAGE),
        name: Option<String> = Optional(PatternName),
    }
}

pub const COMMAND: Command = Command::with(&["patterns"], "souledit.help", |given, call| {
        let input = Input::read(given)?;
        let texts = ("general.patterns.title", "pattern-mask.error.unknown-pattern");
        list(call, (PatternName::KIND, ALL), texts, input.name.as_deref(), input.page)
    })
.text("general.patterns")
.takes(Input::PARAMS);
