//! `//clearhistory`: deletes the history.

use crate::common::args::{Optional, arguments};
use crate::common::kind::Word;
use crate::{Command, Outcome, SenderKind};

/// The permission to delete the history of others.
const OTHERS: &str = "souledit.history.clear.others";

arguments! {
    struct Input {
        player: Option<String> = Optional(Word),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["clearhistory"],
    familiar: &[],
    permission: "souledit.history.clear",
    sender: SenderKind::Any,
    text: "history.clearhistory",
    params: Input::PARAMS,
    run: |given, call| {
        let whose = call.whose(Input::read(given)?.player, OTHERS)?;
        call.may_wait(whose)?;
        Ok(Outcome::ClearHistory(whose))
    },
};
