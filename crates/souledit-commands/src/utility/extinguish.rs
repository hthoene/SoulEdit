//! `/extinguish`: puts out the fire around.

use souledit_core::mask::MaskPlan;
use soulkit::arguments;
use soulkit::command::Preset;

use super::nearby::{LENGTH, Place};
use crate::blocks::{FIRE, states_of};
use crate::{Command, SoulEdit};
use crate::sizes::within_radius;

arguments! {
    struct Input for SoulEdit {
        radius: u32 = Preset(within_radius(LENGTH), "40", "extinguish-radius", "The radius of /extinguish."),
    }
}

pub const COMMAND: Command = Command::with(&["extinguish", "ex", "ext"], "souledit.utility.extinguish", |given, call| {
    let radius = Input::read(given)?.radius;
    let place = Place::of(call)?;
    let fire = MaskPlan::states(states_of(&place.context.states, &FIRE));
    place.clear(place.cube(radius)?, Some(fire))
})
.text("utility.extinguish")
.takes(Input::PARAMS);
