//! `//redo`: repeats edits that were taken back.

use souledit_core::history::Direction;

use super::{Which, replay};
use crate::{Command, SenderKind};

/// The permission to do so with the edits of others.
const OTHERS: &str = "souledit.history.redo.others";

pub const COMMAND: Command = Command {
    group: None,
    names: &["redo"],
    familiar: &[],
    permission: "souledit.history.redo",
    sender: SenderKind::Any,
    text: "history.redo",
    params: Which::PARAMS,
    run: |given, call| replay(given, call, Direction::Redo, OTHERS),
};
