//! `//contract`: moves sides of the selection inwards.

use souledit_core::common::shape::Sides;
use soulkit::arguments;
use soulkit::command::{Optional, Or, Required};
use soulkit::command::direction::Direction;
use soulkit::command::kind::{Diagonals, Directions};
use soulkit::message::Message;

use super::change::{reshape, together};
use super::expand::Blocks;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        amount: i32 = Required(Blocks("selection.contract.negative")),
        reverse: Option<i32> = Optional(Blocks("selection.contract.negative")),
        directions: Vec<Direction> = Or(Directions(Diagonals::Yes), "me"),
    }
}

pub const COMMAND: Command = Command::with(&["/contract"], "souledit.selection.contract", |given, call| {
        let input = Input::read(given)?;
        let reverse = input.reverse.unwrap_or(0);
        let sides = together(&input.directions, |to| {
            Sides::contract(to, input.amount, reverse)
        });
        let done = Message::new("selection.contract.done");
        reshape(call, done, |selection| selection.resize(&sides))
    })
.text("selection.contract")
.takes(Input::PARAMS);
