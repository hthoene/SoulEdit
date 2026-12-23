//! `//confirm`: runs the command that waits for it.

use soulkit::message::Message;

use crate::{Command, Failure, };

pub const COMMAND: Command = Command::with(&["/confirm"], "souledit.confirm", |_, call| {
        let now_ms = call.host.now_ms();
        let waiting = call.session.change(|session| session.waiting.take());
        Err(match waiting {
            Some(waiting) if now_ms <= waiting.until_ms => {
                Failure::Confirmed(waiting.command, waiting.line)
            }
            _ => Message::new("general.confirm.nothing").into(),
        })
    })
.text("general.confirm");
