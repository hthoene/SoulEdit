//! `//`: switches the super pickaxe.

use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::command::kind::SWITCH;
use soulkit::message::Message;

use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        state: Option<bool> = Optional(SWITCH),
    }
}

pub const COMMAND: Command = Command::with(&["/", ","], "souledit.superpickaxe", |given, call| {
    let wanted = Input::read(given)?.state;
    let is_on = call.session.change(|session| {
        let is_on = &mut session.pickaxe.is_on;
        *is_on = wanted.unwrap_or(!*is_on);
        *is_on
    });
    Ok(Outcome::reply(Message::new(if is_on {
        "pickaxe.toggle.on"
    } else {
        "pickaxe.toggle.off"
    })))
})
.text("pickaxe.toggle")
.takes(Input::PARAMS)
.player();
