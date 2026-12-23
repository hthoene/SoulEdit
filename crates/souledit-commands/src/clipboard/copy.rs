//! `//copy`: puts the region into the clipboard.

use souledit_core::mask::MaskPlan;
use soulkit::arguments;
use soulkit::command::{Setting, Switch};

use super::copying::{self, Order};
use crate::blocks::BlockMask;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        entities: bool = Switch('e'),
        biomes: bool = Switch('b'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

pub const COMMAND: Command = Command::with(&["/copy"], "souledit.clipboard.copy", |given, call| {
        let region = call.region()?;
        let input = Input::read(given)?;
        let order = Order {
            mask: input.mask,
            cut: None,
            entities: input.entities,
            biomes: input.biomes,
        };
        copying::copy(call, region, order)
    })
.text("clipboard.copy")
.takes(Input::PARAMS);
