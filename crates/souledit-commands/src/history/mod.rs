//! Commands that take edits back and repeat them.

mod steps;
#[cfg(test)]
mod tests;

use souledit_core::history::Direction;
use soulkit::command::caller::OnlinePlayer;
use soulkit::command::kind::{OnePlayer, Whole};
use soulkit::command::{Optional, Or};
use soulkit::{area, arguments};

use crate::{Answer, Call, Command, NewReplay, Outcome, Reader, SoulEdit};

pub(crate) use edits::age;
pub(crate) use steps::unusable;
pub use steps::{Steps, cleared};

area! { Command: clearhistory, edits, redo, undo }

/// Each edit is an order of its own, so there has to be an end.
const MOST: u32 = 10_000;

arguments! {
    /// The arguments of `//undo` and `//redo`.
    struct Which for SoulEdit {
        times: u32 = Or(Whole(1_u32, MOST), "1"),
        player: Option<OnlinePlayer> = Optional(OnePlayer),
    }
}

fn replay(given: &mut Reader<'_>, call: &Call<'_>, direction: Direction, others: &str) -> Answer {
    let Which { times, player } = Which::read(given)?;
    let whose = call.whose(player, others)?;
    call.may_wait(whose)?;
    Ok(Outcome::Replay(NewReplay {
        whose,
        direction,
        times,
    }))
}
