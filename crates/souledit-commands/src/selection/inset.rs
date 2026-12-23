//! `//inset`: shrinks the selection on all sides.

use souledit_core::common::shape::Sides;
use soulkit::arguments;
use soulkit::command::{Required, Switch};
use soulkit::message::Message;

use super::change::{DISTANCE, reshape};
use super::outset::along;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        amount: i32 = Required(DISTANCE),
        horizontal: bool = Switch('h'),
        vertical: bool = Switch('v'),
    }
}

pub const COMMAND: Command = Command::with(&["/inset"], "souledit.selection.inset", |given, call| {
        let input = Input::read(given)?;
        let sides = Sides::outset(-input.amount, along(input.horizontal, input.vertical));
        let done = Message::new("selection.contract.done");
        reshape(call, done, |selection| selection.resize(&sides))
    })
.text("selection.inset")
.takes(Input::PARAMS);
