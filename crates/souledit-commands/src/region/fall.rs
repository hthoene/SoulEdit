//! `//fall`: lets the blocks of the region fall.

use std::sync::Arc;

use souledit_core::common::state::Fact;
use souledit_core::op::{Collapse, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Or, Switch};
use soulkit::message::Message;

use crate::blocks::BlockPattern;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Or(BlockPattern, "air"),
        inside: bool = Switch('m'),
    }
}

pub const COMMAND: Command = Command::with(&["/fall"], "souledit.region.fall", |given, call| {
    let mut region = call.region()?;
    let input = Input::read(given)?;
    let heights = call.host.heights(&region.world);
    let heights =
        heights.ok_or_else(|| Message::new("common.edit.world-gone").arg(region.world.clone()))?;
    let context = call.context()?;
    let collapse = Collapse {
        shape: Arc::clone(&region.shape),
        floor: *heights.start(),
        stays_inside: input.inside,
        air: context.states.with_fact(Fact::Air).clone(),
        pattern: input.pattern,
        shared: Arc::clone(&context.shared),
    };
    let operation = Operation::Column(Box::new(collapse));
    region.shape = Arc::new(operation.bounds());
    call.edit(region, operation)
})
.text("region.fall")
.takes(Input::PARAMS);
