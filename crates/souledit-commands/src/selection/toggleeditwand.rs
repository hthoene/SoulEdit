//! `/toggleeditwand`: switches the wand off, so that its item works as usual.

use soulkit::message::Message;

use crate::{Command, Outcome, };

pub const COMMAND: Command = Command::with(&["toggleeditwand"], "souledit.selection.wand.toggle", |_, call| {
        let off = call.session.change(|session| {
            let off = &mut session.selections.wand_off;
            *off = !*off;
            *off
        });
        Ok(Outcome::reply(Message::new(if off {
            "selection.toggleeditwand.off"
        } else {
            "selection.toggleeditwand.on"
        })))
    })
.text("selection.toggleeditwand")
.player();
