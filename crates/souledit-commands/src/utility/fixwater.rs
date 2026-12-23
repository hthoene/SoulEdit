//! `/fixwater`: makes sources of the flowing water around.

use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::SIZE;

use super::connected::{WATER, fix};
use super::nearby::Place;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Required(SIZE),
    }
}

pub const COMMAND: Command = Command::with(&["fixwater"], "souledit.utility.fixwater", |given, call| {
    let radius = Input::read(given)?.radius;
    fix(&Place::of(call)?, radius, &WATER, "utility.fixwater.nothing")
})
.text("utility.fixwater")
.takes(Input::PARAMS);
