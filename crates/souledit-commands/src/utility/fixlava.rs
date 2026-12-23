//! `/fixlava`: makes sources of the flowing lava around.

use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::SIZE;

use super::connected::{fix};
use super::nearby::Place;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Required(SIZE),
    }
}

pub const COMMAND: Command = Command::with(&["fixlava"], "souledit.utility.fixlava", |given, call| {
    let radius = Input::read(given)?.radius;
    fix(&Place::of(call)?, radius, &["lava"], "utility.fixlava.nothing")
})
.text("utility.fixlava")
.takes(Input::PARAMS);
