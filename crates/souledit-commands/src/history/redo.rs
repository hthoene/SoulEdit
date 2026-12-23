//! `//redo`: repeats edits that were taken back.

use souledit_core::history::Direction;

use super::{Which, replay};
use crate::{Command, };

/// The permission to do so with the edits of others.
const OTHERS: &str = "souledit.history.redo.others";

pub const COMMAND: Command = Command::with(&["redo"], "souledit.history.redo", |given, call| replay(given, call, Direction::Redo, OTHERS))
.text("history.redo")
.takes(Which::PARAMS);
