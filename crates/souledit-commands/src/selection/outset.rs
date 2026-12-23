//! `//outset`: grows the selection on all sides.

use souledit_core::common::shape::{Along, Sides};

use super::change::{DISTANCE, reshape};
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
    names: &["/outset"],
    familiar: &[],
    permission: "souledit.selection.outset",
    sender: SenderKind::Any,
    text: "selection.outset",
    params: Input::PARAMS,
    run: |given, call| {
        let input = Input::read(given)?;
        let sides = Sides::outset(input.amount, along(input.horizontal, input.vertical));
        let done = Message::new("selection.expand.done");
        reshape(call, done, |selection| selection.resize(&sides))
    },
};

/// The axes the flags `-h` and `-v` stand for. Both mean the same as none.
pub fn along(horizontal: bool, vertical: bool) -> Along {
    match (horizontal, vertical) {
        (true, false) => Along::Horizontal,
        (false, true) => Along::Vertical,
        _ => Along::All,
    }
}
