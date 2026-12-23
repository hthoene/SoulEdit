//! `/ceil`: goes up to the ceiling.

use souledit_core::common::pos::BlockPos;
use soulkit::arguments;
use soulkit::command::kind::Whole;
use soulkit::command::{Or, Switch};
use soulkit::message::Message;

use super::room::Room;
use super::{TALLEST, hold};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        clearance: i32 = Or(Whole(0, TALLEST), "0"),
        flight: bool = Switch('f'),
        glass: bool = Switch('g'),
    }
}

pub const COMMAND: Command =
    Command::with(&["ceil"], "souledit.navigation.ceil", |given, call| {
        let input = Input::read(given)?;
        let (room, from) = Room::here(call)?;
        let mut above = (from.y + 2..=*room.heights.end()).map(|y| BlockPos { y, ..from });
        let ceiling = above.find(|&at| !room.is_open(at));
        let ceiling = ceiling.ok_or_else(|| Message::new("navigation.ceil.none"))?;
        let to = ceiling.offset([0, -2 - input.clearance, 0]);
        if to.y <= from.y {
            return Err(Message::new("navigation.ceil.too-low").into());
        }
        let how = hold::chosen(call, input.flight, input.glass);
        hold::go(call, room, to, how)
    })
    .text("navigation.ceil")
    .takes(Input::PARAMS)
    .player();
