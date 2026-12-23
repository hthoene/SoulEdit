//! `/removenear`: removes the blocks around that match a mask.

use souledit_core::mask::MaskPlan;
use soulkit::arguments;
use soulkit::command::{Or, Required};

use super::nearby::{LENGTH, Place};
use crate::blocks::BlockMask;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        mask: MaskPlan = Required(BlockMask),
        radius: u32 = Or(LENGTH, "50"),
    }
}

pub const COMMAND: Command = Command::with(&["removenear"], "souledit.utility.removenear", |given, call| {
    let Input { mask, radius } = Input::read(given)?;
    let place = Place::of(call)?;
    place.clear(place.cube(radius)?, Some(mask))
})
.text("utility.removenear")
.takes(Input::PARAMS);
