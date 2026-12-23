//! Commands that take edits back and repeat them.

mod steps;
#[cfg(test)]
mod tests;

use souledit_core::history::Direction;

use crate::common::args::{Optional, Or, Reader, arguments};
use crate::common::kind::{Whole, Word};
use crate::common::spec::area;
use crate::{Answer, Call, NewReplay, Outcome};

pub use steps::{NotLoaded, Steps, cleared};

area! { clearhistory, redo, undo }

/// The permission to change what one may otherwise not, also with other edits.
const BYPASS: &str = "souledit.bypass.regions";
/// Each edit is an order of its own, so there has to be an end.
const MOST: u32 = 10_000;

arguments! {
    /// The arguments of `//undo` and `//redo`.
    struct Which {
        times: u32 = Or(Whole(1_u32, MOST), "1"),
        player: Option<String> = Optional(Word),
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
        respects_regions: call.settings.respect_regions && !call.host.may(BYPASS),
    }))
}
