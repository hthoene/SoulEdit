//! `/extinguish`: puts out the fire around.

use souledit_core::mask::MaskPlan;
use soulkit::arguments;
use soulkit::command::Or;

use super::nearby::{LENGTH, Place};
use crate::blocks::{FIRE, states_of};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        radius: u32 = Or(LENGTH, "40"),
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
