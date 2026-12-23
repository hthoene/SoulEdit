//! `/up`: goes straight up and stays there.

use souledit_core::common::pos::BlockPos;
use soulkit::arguments;
use soulkit::command::kind::Whole;
use soulkit::command::{Required, Switch};
use soulkit::message::Message;

use super::room::Room;
use super::{TALLEST, hold};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        distance: i32 = Required(Whole(1, TALLEST)),
        flight: bool = Switch('f'),
        glass: bool = Switch('g'),
    }
}

pub const COMMAND: Command = Command::with(&["up"], "souledit.navigation.up", |given, call| {
    let input = Input::read(given)?;
    let (room, from) = Room::here(call)?;
    // Glass has to fit below the feet.
    let highest = (from.y + input.distance).min(room.heights.end() + 1);
    let above = (from.y + 1..=highest).map(|y| BlockPos { y, ..from });
    // Whatever the feet are in, the head has to get through.
    let way = above.take_while(|at| room.is_open(at.offset([0, 1, 0])));
    let to = way.last();
    let to = to.ok_or_else(|| Message::new("navigation.up.blocked"))?;
    let how = hold::chosen(call, input.flight, input.glass);
    hold::go(call, room, to, how)
})
.text("navigation.up")
.takes(Input::PARAMS)
.player();
