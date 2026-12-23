//! `/snow`: covers the ground around with snow.

use souledit_core::op::Weather;
use soulkit::arguments;
use soulkit::command::{Optional, Or, Switch};
use soulkit::command::kind::SIZE;

use super::nearby::{LENGTH, Place};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Or(SIZE, "10"),
        height: Option<u32> = Optional(LENGTH),
        stack: bool = Switch('s'),
    }
}

pub const COMMAND: Command = Command::with(&["snow"], "souledit.utility.snow", |given, call| {
    let input = Input::read(given)?;
    Place::of(call)?.weather(input.radius, input.height, |shape, states| {
        Weather::snow(shape, input.stack, states)
    })
})
.text("utility.snow")
.takes(Input::PARAMS);
