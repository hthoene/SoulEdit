//! `/removebelow`: removes the blocks below.

use soulkit::arguments;
use soulkit::command::{Optional, Or};

use super::nearby::{LENGTH, Place};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        size: u32 = Or(LENGTH, "1"),
        height: Option<u32> = Optional(LENGTH),
    }
}

pub const COMMAND: Command = Command::with(&["removebelow"], "souledit.utility.removebelow", |given, call| {
    let Input { size, height } = Input::read(given)?;
    let place = Place::of(call)?;
    let high = place.at.y.saturating_sub(1);
    let low = match height {
        Some(height) => place.at.y.saturating_sub_unsigned(height),
        None => place.heights()?.start().min(&high).to_owned(),
    };
    place.clear(place.column(size, low, high)?, None)
})
.text("utility.removebelow")
.takes(Input::PARAMS);
