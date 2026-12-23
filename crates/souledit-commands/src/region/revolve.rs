//! `//revolve`: repeats the content of the region around an axis.

use souledit_core::common::state::{Axis, Turn};
use souledit_core::mask::MaskPlan;
use soulkit::arguments;
use soulkit::command::kind::Whole;
use soulkit::command::{Required, Setting, Switch};
use soulkit::message::Message;

use super::copies::{Order, Way, put};
use crate::blocks::BlockMask;
use crate::{Command, SoulEdit};

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input for SoulEdit {
        count: i32 = Required(Whole(1, 1_000)),
        reverse: bool = Switch('r'),
        entities: bool = Switch('e'),
        biomes: bool = Switch('b'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

pub const COMMAND: Command = Command::with(&["/revolve"], "souledit.region.revolve", |given, call| {
    let region = call.region()?;
    let input = Input::read(given)?;
    let quarters = match input.count {
        1 => 2,
        3 => 1,
        _ => return Err(Message::new("region.revolve.only-quarters").into()),
    };
    let quarters = if input.reverse { -quarters } else { quarters };
    let turns = (1..=input.count).map(|copy| Turn::around(Axis::Y, copy * quarters));
    let copies = Order {
        way: Way::Around {
            axis: call.placement(&region.world)?,
            turns: turns.collect(),
        },
        left: None,
        mask: input.mask,
        // Copies that meet at the axis do not cut into each other.
        air: false,
        select: false,
        entities: input.entities,
        biomes: input.biomes,
    };
    put(call, region, copies)
})
.text("region.revolve")
.takes(Input::PARAMS);
