//! `/ascend`: goes up by floors.

use soulkit::message::Message;

use super::floors::{Levels, go};
use crate::Command;

pub const COMMAND: Command = Command::with(
    &["ascend", "asc"],
    "souledit.navigation.ascend",
    |given, call| {
        go(
            call,
            Levels::read(given)?,
            // What the player stands in, such as a slab, is no floor above.
            |from, heights| from + 2..=heights.end() + 1,
            Message::new("navigation.ascend.done"),
            Message::new("navigation.ascend.none"),
        )
    },
)
.text("navigation.ascend")
.takes(Levels::PARAMS)
.player();
