//! `/clearclipboard`: empties the clipboard.

use soulkit::message::Message;

use crate::{Answer, Call, Command, Outcome};

pub const COMMAND: Command = Command::with(&["clearclipboard"], "souledit.clipboard.clear", |_, call| clear(call))
.text("clipboard.clearclipboard");

/// Empties the clipboard, or all of them.
pub fn clear(call: &Call<'_>) -> Answer {
    let is_empty = call.session.with(|session| session.clipboards().is_none());
    if is_empty {
        return Err(Message::new("clipboard.empty").into());
    }
    call.session.change(|session| session.set_clipboards(None));
    Ok(Outcome::reply(Message::new("clipboard.clearclipboard.done")))
}
