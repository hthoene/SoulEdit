//! `/clearclipboard`: empties the clipboard.

use soulkit::message::Message;

use super::held;
use crate::{Command, Outcome, };

pub const COMMAND: Command = Command::with(&["clearclipboard"], "souledit.clipboard.clear", |_, call| {
        held(call)?;
        call.session.change(|session| session.set_clipboard(None));
        Ok(Outcome::reply(Message::new("clipboard.clearclipboard.done")))
    })
.text("clipboard.clearclipboard");
