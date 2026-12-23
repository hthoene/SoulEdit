//! `//outset`: grows the selection on all sides.

use souledit_core::common::shape::{Along, Sides};
use soulkit::arguments;
use soulkit::command::{Required, Switch};
use soulkit::message::Message;

use super::change::{DISTANCE, reshape};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        amount: i32 = Required(DISTANCE),
        horizontal: bool = Switch('h'),
        vertical: bool = Switch('v'),
    }
}

pub const COMMAND: Command = Command::with(&["/outset"], "souledit.selection.outset", |given, call| {
        let input = Input::read(given)?;
        let sides = Sides::outset(input.amount, along(input.horizontal, input.vertical));
        let done = Message::new("selection.expand.done");
        reshape(call, done, |selection| selection.resize(&sides))
    })
.text("selection.outset")
.takes(Input::PARAMS);

/// The axes the flags `-h` and `-v` stand for. Both mean the same as none.
pub fn along(horizontal: bool, vertical: bool) -> Along {
    match (horizontal, vertical) {
        (true, false) => Along::Horizontal,
        (false, true) => Along::Vertical,
        _ => Along::All,
    }
}
