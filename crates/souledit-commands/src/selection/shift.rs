//! `//shift`: moves the selection without its blocks.

use super::change::{FARTHEST, reshape};
use crate::common::args::{Or, Required, arguments};
use crate::common::direction::Direction;
use crate::common::kind::{Diagonals, Directions, Whole};
use crate::common::message::Message;
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        amount: i32 = Required(Whole(-FARTHEST, FARTHEST)),
        directions: Vec<Direction> = Or(Directions(Diagonals::Yes), "me"),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/shift"],
    familiar: &[],
    permission: "souledit.selection.shift",
    sender: SenderKind::Any,
    text: "selection.shift",
    params: Input::PARAMS,
    run: |given, call| {
        let input = Input::read(given)?;
        let mut by = [0_i32; 3];
        for direction in &input.directions {
            for (sum, step) in by.iter_mut().zip(direction.step()) {
                *sum = sum.saturating_add(step * input.amount);
            }
        }
        let done = Message::new("selection.shift.done");
        reshape(call, done, |selection| selection.shift(by))
    },
};
