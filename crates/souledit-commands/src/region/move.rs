//! `//move`: moves the content of the region.

use souledit_core::mask::MaskPlan;
use souledit_core::pattern::Pattern;

use super::copies::{COUNT, Order, put};
use crate::Command;
use crate::blocks::{BlockMask, BlockPattern};
use crate::common::args::{Or, Setting, Switch, arguments};
use crate::common::kind::Offset;

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input {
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

pub const COMMAND: Command = Command::new(&["/move"], "souledit.region.move", |given, call| {
    let region = call.region()?;
    let input = Input::read(given)?;
    let distance = |step: i32| i64::from(step) * i64::from(input.count);
    let moved = Order {
        step: input.offset.map(distance),
        count: 1,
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
