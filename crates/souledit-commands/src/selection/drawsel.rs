//! `//drawsel`: shows the outline of the selection.

use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::command::kind::SWITCH;
use soulkit::message::Message;

use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        on: Option<bool> = Optional(SWITCH),
    }
}

pub const COMMAND: Command = Command::with(&["/drawsel"], "souledit.selection.draw", |given, call| {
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
    })
.text("selection.drawsel")
.takes(Input::PARAMS)
.player();
