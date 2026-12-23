//! `/unstuck`: gets the player out of a block.

use soulkit::message::Message;

use super::room::Room;
use crate::{Command, Move, Outcome};

pub const COMMAND: Command = Command::with(
    &["unstuck", "!"],
    "souledit.navigation.unstuck",
    |_, call| {
        let (room, from) = Room::here(call)?;
        // There is always a place: right above the world is room.
        let to = room.first_free(from).filter(|&to| to != from);
        let to = to.ok_or_else(|| Message::new("navigation.unstuck.free"))?;
        Ok(Outcome::Move(Move::to(room.world, to)))
    },
)
.text("navigation.unstuck")
.player();
