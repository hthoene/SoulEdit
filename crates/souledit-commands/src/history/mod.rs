//! Commands that take edits back and repeat them.

mod steps;
#[cfg(test)]
mod tests;

use std::time::{Duration, SystemTime};

use souledit_core::history::Direction;
use soulkit::command::caller::OnlinePlayer;
use soulkit::command::kind::{OnePlayer, Span, Whole};
use soulkit::command::{Optional, Or};
use soulkit::{area, arguments};

use crate::{Answer, Call, Command, NewReplay, Outcome, Reader, SoulEdit};

pub(crate) use frb::owner;
pub(crate) use steps::unusable;
pub use steps::{Steps, cleared};

area! { Command: clearhistory, edits, frb, redo, undo }

/// Each edit is an order of its own, so there has to be an end.
const MOST: u32 = 10_000;

arguments! {
    /// The arguments of `//undo` and `//redo`.
    struct Which for SoulEdit {
        times: u32 = Or(Whole(1_u32, MOST), "1"),
        player: Option<OnlinePlayer> = Optional(OnePlayer),
    }
}

/// The time in milliseconds since 1970.
pub fn now_ms() -> u64 {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    now.map_or(0, in_ms)
}

/// How long ago something was, as players type it.
pub(crate) const AGE: Span = Span(Duration::ZERO, Duration::from_hours(1_000 * 365 * 24));

pub(crate) fn in_ms(length: Duration) -> u64 {
    u64::try_from(length.as_millis()).unwrap_or(u64::MAX)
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
