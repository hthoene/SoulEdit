//! `//move`: moves the content of the region.

use souledit_core::mask::MaskPlan;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Or, Setting, Switch};
use soulkit::command::kind::Offset;

use super::copies::{COUNT, Order, Way, put};
use crate::{Command, SoulEdit};
use crate::blocks::{BlockMask, BlockPattern};

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input for SoulEdit {
        count: u32 = Or(COUNT, "1"),
        offset: [i32; 3] = Or(Offset, "me"),
        pattern: Box<dyn Pattern> = Or(BlockPattern, "air"),
        select: bool = Switch('s'),
        no_air: bool = Switch('a'),
        entities: bool = Switch('e'),
        biomes: bool = Switch('b'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

pub const COMMAND: Command = Command::with(&["/move"], "souledit.region.move", |given, call| {
    let region = call.region()?;
    let input = Input::read(given)?;
    let distance = |step: i32| i64::from(step) * i64::from(input.count);
    let moved = Order {
        way: Way::Steps {
            step: input.offset.map(distance),
            count: 1,
        },
        left: Some(input.pattern),
        mask: input.mask,
        air: !input.no_air,
        select: input.select,
        entities: input.entities,
        biomes: input.biomes,
    };
    put(call, region, moved)
})
.text("region.move")
.takes(Input::PARAMS);
