//! `/clearclipboard`: empties the clipboard.

use super::held;
use crate::common::message::Message;
use crate::{Command, Outcome, SenderKind};

pub const COMMAND: Command = Command {
    group: None,
    names: &["clearclipboard"],
    familiar: &[],
    permission: "souledit.clipboard.clear",
    sender: SenderKind::Any,
    text: "clipboard.clearclipboard",
    params: &[],
    run: |_, call| {
        held(call)?;
        call.session.change(|session| session.set_clipboard(None));
        Ok(Outcome::reply(Message::new("clipboard.clearclipboard.done")))
    },
};
