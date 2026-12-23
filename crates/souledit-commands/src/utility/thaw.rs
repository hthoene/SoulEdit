//! `/thaw`: melts snow and ice around.

use souledit_core::op::Weather;
use soulkit::arguments;
use soulkit::command::{Optional, Or};
use soulkit::command::kind::SIZE;

use super::nearby::{LENGTH, Place};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Or(SIZE, "10"),
        height: Option<u32> = Optional(LENGTH),
    }
}

pub const COMMAND: Command = Command::with(&["thaw"], "souledit.utility.thaw", |given, call| {
    let Input { radius, height } = Input::read(given)?;
    Place::of(call)?.weather(radius, height, Weather::thaw)
})
.text("utility.thaw")
.takes(Input::PARAMS);
