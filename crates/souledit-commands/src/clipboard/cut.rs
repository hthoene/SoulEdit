//! `//cut`: puts the region into the clipboard and something else in its place.

use souledit_core::mask::MaskPlan;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Or, Setting, Switch};

use super::copying::{self, Order};
use crate::blocks::{BlockMask, BlockPattern};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Or(BlockPattern, "air"),
        entities: bool = Switch('e'),
        biomes: bool = Switch('b'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

pub const COMMAND: Command = Command::with(&["/cut"], "souledit.clipboard.cut", |given, call| {
        let region = call.region()?;
        let input = Input::read(given)?;
        let order = Order {
            mask: input.mask,
            cut: Some(input.pattern),
            entities: input.entities,
            biomes: input.biomes,
        };
        copying::copy(call, region, order)
    })
.text("clipboard.cut")
.takes(Input::PARAMS);
