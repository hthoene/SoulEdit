//! `/transforms`: what there is to change where blocks are placed.

use souledit_core::transform::named::ALL;

use super::listing::{TransformName, list};
use crate::{Command, SoulEdit};
use soulkit::arguments;
use soulkit::command::kind::PAGE;
use soulkit::command::{Optional, Setting};

arguments! {
    struct Input for SoulEdit {
        page: Option<usize> = Setting('p', PAGE),
        name: Option<String> = Optional(TransformName),
    }
}

pub const COMMAND: Command = Command::with(&["transforms"], "souledit.help", |given, call| {
        let input = Input::read(given)?;
        let texts = ("general.transforms.title", "transform.error.unknown");
        list(call, (TransformName::KIND, ALL), texts, input.name.as_deref(), input.page)
    })
.text("general.transforms")
.takes(Input::PARAMS);
