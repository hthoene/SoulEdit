//! `//contract`: moves sides of the selection inwards.

use souledit_core::common::shape::Sides;

use super::change::{reshape, together};
use super::expand::Blocks;
use crate::common::args::{Optional, Or, Required, arguments};
use crate::common::direction::Direction;
use crate::common::kind::{Diagonals, Directions};
use crate::common::message::Message;
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        amount: i32 = Required(Blocks("selection.contract.negative")),
        reverse: Option<i32> = Optional(Blocks("selection.contract.negative")),
        directions: Vec<Direction> = Or(Directions(Diagonals::Yes), "me"),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/contract"],
    familiar: &[],
    permission: "souledit.selection.contract",
    sender: SenderKind::Any,
    text: "selection.contract",
    params: Input::PARAMS,
    run: |given, call| {
        let input = Input::read(given)?;
        let reverse = input.reverse.unwrap_or(0);
        let sides = together(&input.directions, |to| {
            Sides::contract(to, input.amount, reverse)
        });
        let done = Message::new("selection.contract.done");
        reshape(call, done, |selection| selection.resize(&sides))
    },
};
