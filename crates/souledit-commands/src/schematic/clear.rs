//! `/schem clear`: empties the clipboard, as `/clearclipboard`.

use super::GROUP;
use crate::Command;
use crate::clipboard::clear;

pub const COMMAND: Command = Command::with(&["clear"], "souledit.clipboard.clear", |_, call| clear(call))
.within(&GROUP)
.text("clipboard.clearclipboard");
