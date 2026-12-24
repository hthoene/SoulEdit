//! `/green`: lets grass grow on the dirt around.

use souledit_core::op::Weather;
use soulkit::arguments;
use soulkit::command::{Optional, Preset, Switch};
use soulkit::command::kind::SIZE;

use super::nearby::{LENGTH, Place};
use crate::{Command, SoulEdit};
use crate::sizes::within_radius;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Preset(within_radius(SIZE), "10", "green-radius", "The radius of /green."),
        height: Option<u32> = Optional(LENGTH),
        coarse: bool = Switch('f'),
    }
}

pub const COMMAND: Command = Command::with(&["green"], "souledit.utility.green", |given, call| {
    let input = Input::read(given)?;
    Place::of(call)?.weather(input.radius, input.height, |shape, states| {
        Weather::green(shape, input.coarse, states)
    })
})
.text("utility.green")
.takes(Input::PARAMS);
