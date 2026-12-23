//! `//undo`: takes back the last edits.

use souledit_core::history::Direction;

use super::{Which, replay};
use crate::{Command, SenderKind};

/// The permission to do so with the edits of others.
const OTHERS: &str = "souledit.history.undo.others";

pub const COMMAND: Command = Command {
    group: None,
    names: &["undo"],
    familiar: &[],
    permission: "souledit.history.undo",
    sender: SenderKind::Any,
    text: "history.undo",
    params: Which::PARAMS,
    run: |given, call| replay(given, call, Direction::Undo, OTHERS),
};
