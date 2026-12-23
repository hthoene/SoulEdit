//! `//clearhistory`: deletes the history.

use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::command::caller::OnlinePlayer;
use soulkit::command::kind::OnePlayer;

use crate::{Command, Outcome, SoulEdit};

/// The permission to delete the history of others.
const OTHERS: &str = "souledit.history.clear.others";

arguments! {
    struct Input for SoulEdit {
        player: Option<OnlinePlayer> = Optional(OnePlayer),
    }
}

pub const COMMAND: Command = Command::with(&["clearhistory"], "souledit.history.clear", |given, call| {
        let whose = call.whose(Input::read(given)?.player, OTHERS)?;
        call.may_wait(whose)?;
        Ok(Outcome::ClearHistory(whose))
    })
.text("history.clearhistory")
.takes(Input::PARAMS);
