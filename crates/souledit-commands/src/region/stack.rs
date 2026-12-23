//! `//stack`: repeats the content of the region.

use souledit_core::mask::MaskPlan;
use soulkit::arguments;
use soulkit::command::{Or, Setting, Switch};
use soulkit::command::kind::Offset;

use super::copies::{COUNT, Order, Way, put};
use crate::{Command, SoulEdit};
use crate::blocks::BlockMask;

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input for SoulEdit {
        count: u32 = Or(COUNT, "1"),
        offset: [i32; 3] = Or(Offset, "me"),
        select: bool = Switch('s'),
        no_air: bool = Switch('a'),
        entities: bool = Switch('e'),
        biomes: bool = Switch('b'),
        blocks: bool = Switch('r'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

pub const COMMAND: Command = Command::with(&["/stack"], "souledit.region.stack", |given, call| {
    let region = call.region()?;
    let input = Input::read(given)?;
    let size = if input.blocks {
        [1; 3]
    } else {
        region.shape.bounds().size()
    };
    let step = |axis| i64::from(input.offset[axis]).saturating_mul(i64::from(size[axis]));
    let copies = Order {
        way: Way::Steps {
            step: std::array::from_fn(step),
            count: input.count,
        },
        left: None,
        mask: input.mask,
        air: !input.no_air,
        select: input.select,
        entities: input.entities,
        biomes: input.biomes,
    };
    put(call, region, copies)
})
.text("region.stack")
.takes(Input::PARAMS);
