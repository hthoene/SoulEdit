//! `/thaw`: melts snow and ice around.

use souledit_core::op::Weather;
use soulkit::arguments;
use soulkit::command::{Optional, Preset};
use soulkit::command::kind::SIZE;

use super::nearby::{LENGTH, Place};
use crate::{Command, SoulEdit};
use crate::sizes::within_radius;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Preset(within_radius(SIZE), "10", "thaw-radius", "The radius of /thaw."),
        height: Option<u32> = Optional(LENGTH),
    }
}

pub const COMMAND: Command = Command::with(&["thaw"], "souledit.utility.thaw", |given, call| {
    let Input { radius, height } = Input::read(given)?;
    Place::of(call)?.weather(radius, height, Weather::thaw)
})
.text("utility.thaw")
.takes(Input::PARAMS);
