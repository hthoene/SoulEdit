//! `//flip`: mirrors the clipboard.

use souledit_core::common::state::{Axis, Turn};

use super::held;
use crate::common::args::{Or, arguments};
use crate::common::direction::Direction;
use crate::common::kind::{Diagonals, OneDirection};
use crate::common::message::Message;
use crate::{Command, Outcome, SenderKind};

arguments! {
    struct Input {
        direction: Direction = Or(OneDirection(Diagonals::No), "me"),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/flip", "/mirror"],
    familiar: &[],
    permission: "souledit.clipboard.flip",
    sender: SenderKind::Any,
    text: "clipboard.flip",
    params: Input::PARAMS,
    run: |given, call| {
        let axis = match Input::read(given)?.direction.step() {
            [0, 0, _] => Axis::Z,
            [0, ..] => Axis::Y,
            _ => Axis::X,
        };
        let turned = held(call)?.turned(Turn::mirror(axis));
        call.session
            .change(|session| session.set_clipboard(Some(turned)));
        Ok(Outcome::reply(Message::new("clipboard.flip.done")))
    },
};
