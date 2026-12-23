//! `//drawsel`: shows the outline of the selection.

use crate::common::args::{Optional, arguments};
use crate::common::kind::SWITCH;
use crate::common::message::Message;
use crate::{Command, Outcome, SenderKind};

arguments! {
    struct Input {
        on: Option<bool> = Optional(SWITCH),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/drawsel"],
    familiar: &[],
    permission: "souledit.selection.draw",
    sender: SenderKind::Player,
    text: "selection.drawsel",
    params: Input::PARAMS,
    run: |given, call| {
        let wanted = Input::read(given)?.on;
        let default = call.settings.selection.draw_default;
        let on = call.session.change(|session| {
            let drawn = &mut session.selections.drawn;
            let on = wanted.unwrap_or_else(|| !drawn.unwrap_or(default));
            *drawn = Some(on);
            on
        });
        Ok(Outcome::reply(Message::new(if on {
            "selection.drawsel.on"
        } else {
            "selection.drawsel.off"
        })))
    },
};
