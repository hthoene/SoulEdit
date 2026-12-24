//! `/restorechunks`: brings back what `/delchunks` has deleted.

use soulkit::arguments;
use soulkit::command::Or;
use soulkit::command::kind::Whole;

use super::delchunks::check;
use crate::{Command, NewRestoring, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        number: usize = Or(Whole(1_usize, 100_000), "1"),
    }
}

pub const COMMAND: Command = Command::with(&["restorechunks"], "souledit.chunk.restore", |given, call| {
        let number = Input::read(given)?.number;
        check(call)?;
        let world = call.world()?;
        Ok(Outcome::RestoreChunks(NewRestoring { world, number }))
    })
.text("chunk.restorechunks")
.takes(Input::PARAMS);
