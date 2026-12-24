//! `/masks`: what there is besides plain blocks to choose blocks by.

use souledit_core::mask::named::ALL;

use super::listing::{MaskName, list};
use crate::{Command, SoulEdit};
use soulkit::arguments;
use soulkit::command::kind::PAGE;
use soulkit::command::{Optional, Setting};

arguments! {
    struct Input for SoulEdit {
        page: Option<usize> = Setting('p', PAGE),
        name: Option<String> = Optional(MaskName),
    }
}

pub const COMMAND: Command = Command::with(&["masks"], "souledit.help", |given, call| {
        let input = Input::read(given)?;
        let texts = ("general.masks.title", "pattern-mask.error.unknown-mask");
        list(call, (MaskName::KIND, ALL), texts, input.name.as_deref(), input.page)
    })
.text("general.masks")
.takes(Input::PARAMS);
