//! `//confirm`: runs the command that waits for it.

use crate::common::message::Message;
use crate::{Command, Failure, SenderKind};

pub const COMMAND: Command = Command {
    group: None,
    names: &["/confirm"],
    familiar: &[],
    permission: "souledit.confirm",
    sender: SenderKind::Any,
    text: "general.confirm",
    params: &[],
    run: |_, call| {
        let now_ms = call.host.now_ms();
        let waiting = call.session.change(|session| session.waiting.take());
        Err(match waiting {
            Some(waiting) if now_ms <= waiting.until_ms => {
                Failure::Confirmed(waiting.command, waiting.line)
            }
            _ => Message::new("general.confirm.nothing").into(),
        })
    },
};
