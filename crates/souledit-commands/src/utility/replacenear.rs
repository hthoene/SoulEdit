//! `/replacenear`: puts a pattern on the blocks around that match a mask.

use souledit_core::mask::MaskPlan;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Ignored, Or, Required};

use super::nearby::{LENGTH, Place};
use crate::blocks::{BlockMask, BlockPattern};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        radius: u32 = Required(LENGTH),
        mask: MaskPlan = Or(BlockMask, "#existing"),
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        _force: () = Ignored('f'),
    }
}

pub const COMMAND: Command = Command::with(&["replacenear"], "souledit.utility.replacenear", |given, call| {
    let input = Input::read(given)?;
    let place = Place::of(call)?;
    place.fill(place.cube(input.radius)?, Some(input.mask), input.pattern)
})
.text("utility.replacenear")
.takes(Input::PARAMS);
