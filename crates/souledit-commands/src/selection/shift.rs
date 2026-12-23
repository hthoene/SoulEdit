//! `//shift`: moves the selection without its blocks.

use soulkit::arguments;
use soulkit::command::{Or, Required};
use soulkit::command::direction::Direction;
use soulkit::command::kind::{Diagonals, Directions, Whole};
use soulkit::message::Message;

use super::change::{FARTHEST, reshape};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        amount: i32 = Required(Whole(-FARTHEST, FARTHEST)),
        directions: Vec<Direction> = Or(Directions(Diagonals::Yes), "me"),
    }
}

pub const COMMAND: Command = Command::with(&["/shift"], "souledit.selection.shift", |given, call| {
        let input = Input::read(given)?;
        let mut by = [0_i32; 3];
        for direction in &input.directions {
            for (sum, step) in by.iter_mut().zip(direction.step()) {
                *sum = sum.saturating_add(step * input.amount);
            }
        }
        let done = Message::new("selection.shift.done");
        reshape(call, done, |selection| selection.shift(by))
    })
.text("selection.shift")
.takes(Input::PARAMS);
