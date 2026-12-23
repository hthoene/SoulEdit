//! `//inset`: shrinks the selection on all sides.

use souledit_core::common::shape::Sides;

use super::change::{DISTANCE, reshape};
use super::outset::along;
use crate::common::args::{Required, Switch, arguments};
use crate::common::message::Message;
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        amount: i32 = Required(DISTANCE),
        horizontal: bool = Switch('h'),
        vertical: bool = Switch('v'),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/inset"],
    familiar: &[],
    permission: "souledit.selection.inset",
    sender: SenderKind::Any,
    text: "selection.inset",
    params: Input::PARAMS,
    run: |given, call| {
        let input = Input::read(given)?;
        let sides = Sides::outset(-input.amount, along(input.horizontal, input.vertical));
        let done = Message::new("selection.contract.done");
        reshape(call, done, |selection| selection.resize(&sides))
    },
};
