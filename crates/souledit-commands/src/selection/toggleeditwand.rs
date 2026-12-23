//! `/toggleeditwand`: switches the wand off, so that its item works as usual.

use crate::common::message::Message;
use crate::{Command, Outcome, SenderKind};

pub const COMMAND: Command = Command {
    group: None,
    names: &["toggleeditwand"],
    familiar: &[],
    permission: "souledit.selection.wand.toggle",
    sender: SenderKind::Player,
    text: "selection.toggleeditwand",
    params: &[],
    run: |_, call| {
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
    },
};
