//! `/descend`: goes down by floors.

use soulkit::message::Message;

use super::floors::{Levels, go};
use crate::Command;

pub const COMMAND: Command = Command::with(
    &["descend", "desc"],
    "souledit.navigation.descend",
    |given, call| {
        go(
            call,
            Levels::read(given)?,
            |from, heights| (heights.start() + 1..from).rev(),
            Message::new("navigation.descend.done"),
            Message::new("navigation.descend.none"),
        )
    },
)
.text("navigation.descend")
.takes(Levels::PARAMS)
.player();
