//! `//undo`: takes back the last edits.

use souledit_core::history::Direction;

use super::{Which, replay};
use crate::{Command, };

/// The permission to do so with the edits of others.
const OTHERS: &str = "souledit.history.undo.others";

pub const COMMAND: Command = Command::with(&["undo"], "souledit.history.undo", |given, call| replay(given, call, Direction::Undo, OTHERS))
.text("history.undo")
.takes(Which::PARAMS);
