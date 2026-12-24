//! `//revolve`: repeats the content of the region around an axis.

use souledit_core::common::slant::Pose;
use souledit_core::common::state::{Axis, Turn};
use souledit_core::mask::MaskPlan;
use soulkit::arguments;
use soulkit::command::kind::Whole;
use soulkit::command::{Required, Setting, Switch};

use super::copies::{Order, Way, put};
use crate::blocks::BlockMask;
use crate::{Command, SoulEdit};

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input for SoulEdit {
        count: i32 = Required(Whole(1, 360)),
        reverse: bool = Switch('r'),
        entities: bool = Switch('e'),
        biomes: bool = Switch('b'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

pub const COMMAND: Command = Command::with(&["/revolve"], "souledit.region.revolve", |given, call| {
    let region = call.region()?;
    let input = Input::read(given)?;
    let all = input.count + 1;
    let poses = (1..all).map(|copy| {
        let copy = if input.reverse { all - copy } else { copy };
        // Quarters by themselves, so that copies at a right angle to each other are the same.
        let (quarters, left) = (copy * 4 / all, copy * 4 % all);
        let left = Pose::around(Axis::Y, f64::from(left) * 90.0 / f64::from(all));
        left.then(Turn::around(Axis::Y, quarters))
    });
    let copies = Order {
        way: Way::Around {
            axis: call.placement(&region.world)?,
            poses: poses.collect(),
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
