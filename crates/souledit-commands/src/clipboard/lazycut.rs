//! `//lazycut`: as `//cut`, but entities come along unless `-e` leaves them out.

use souledit_core::mask::MaskPlan;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Setting, Switch};
use soulkit::command::Kind;

use super::copying::{self, Order};
use crate::blocks::{BlockMask, BlockPattern};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        no_entities: bool = Switch('e'),
        biomes: bool = Switch('b'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

pub const COMMAND: Command = Command::with(&["/lazycut"], "souledit.clipboard.cut", |given, call| {
        let region = call.region()?;
        let input = Input::read(given)?;
        let air: Box<dyn Pattern> = BlockPattern.parse("air", call.host)?;
        let order = Order {
            mask: input.mask,
            cut: Some(air),
            entities: !input.no_entities,
            biomes: input.biomes,
        };
        copying::copy(call, region, order)
    })
.text("clipboard.lazycut")
.takes(Input::PARAMS);
