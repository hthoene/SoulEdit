//! `//flip`: mirrors the clipboard.

use souledit_core::common::state::{Axis, Turn};
use soulkit::arguments;
use soulkit::command::Or;
use soulkit::command::direction::Direction;
use soulkit::command::kind::{Diagonals, OneDirection};
use soulkit::message::Message;

use super::held;
use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        direction: Direction = Or(OneDirection(Diagonals::No), "me"),
    }
}

pub const COMMAND: Command = Command::with(&["/flip", "/mirror"], "souledit.clipboard.flip", |given, call| {
        let axis = match Input::read(given)?.direction.step() {
            [0, 0, _] => Axis::Z,
            [0, ..] => Axis::Y,
            _ => Axis::X,
        };
        let turned = held(call)?.turned(Turn::mirror(axis));
        call.session
            .change(|session| session.set_clipboard(Some(turned)));
        Ok(Outcome::reply(Message::new("clipboard.flip.done")))
    })
.text("clipboard.flip")
.takes(Input::PARAMS);
