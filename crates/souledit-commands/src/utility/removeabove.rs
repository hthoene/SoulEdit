//! `/removeabove`: removes the blocks above.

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

pub const COMMAND: Command = Command::with(&["removeabove"], "souledit.utility.removeabove", |given, call| {
    let Input { size, height } = Input::read(given)?;
    let place = Place::of(call)?;
    let low = place.at.y;
    let high = match height {
        Some(height) => low.saturating_add_unsigned(height - 1),
        None => place.heights()?.end().max(&low).to_owned(),
    };
    place.clear(place.column(size, low, high)?, None)
})
.text("utility.removeabove")
.takes(Input::PARAMS);
