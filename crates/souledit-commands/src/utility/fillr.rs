//! `//fillr`: fills a hole with all that belongs to it.

use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::Cylinder;
use souledit_core::common::state::{Direction, Fact};
use souledit_core::mask::MaskPlan;
use souledit_core::op::Steps;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Optional, Required};
use soulkit::command::kind::SIZE;

use super::connected::Connected;
use super::nearby::{LENGTH, Place, whole};
use crate::blocks::BlockPattern;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Required(SIZE),
        depth: Option<u32> = Optional(LENGTH),
    }
}

pub const COMMAND: Command = Command::with(&["/fillr"], "souledit.utility.fillr", |given, call| {
    let input = Input::read(given)?;
    let place = Place::of(call)?;
    call.check_radius(input.radius)?;
    let depth = input.depth.unwrap_or(whole(input.radius).max(1));
    let lowest = BlockPos {
        y: place.at.y.saturating_sub_unsigned(depth - 1),
        ..place.at
    };
    let air = place.context.states.with_fact(Fact::Air).clone();
    Connected {
        start: Arc::new(BlockBox::new(place.at, place.at)),
        within: Arc::new(Cylinder::new(lowest, [input.radius; 2], place.at.y)),
        through: MaskPlan::states(air),
        steps: Steps::Sides(&Direction::ALL),
        further: None,
        mask: None,
        pattern: input.pattern,
        nothing: "utility.fill.nothing",
    }
    .edit(&place)
})
.text("utility.fillr")
.takes(Input::PARAMS);
