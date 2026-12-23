//! `//hollow`: takes out the inside of the objects in the region.

use std::sync::Arc;

use souledit_core::common::state::Fact;
use souledit_core::mask::MaskPlan;
use souledit_core::op::Hollow;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::Or;
use soulkit::command::kind::Whole;

use crate::blocks::BlockPattern;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        thickness: u32 = Or(Whole(0_u32, 1_000_000), "1"),
        pattern: Box<dyn Pattern> = Or(BlockPattern, "air"),
    }
}

pub const COMMAND: Command = Command::with(&["/hollow"], "souledit.region.hollow", |given, call| {
    let region = call.region()?;
    let input = Input::read(given)?;
    let context = call.context()?;
    let states = &context.states;
    let hollow = Hollow {
        shape: Arc::clone(&region.shape),
        open: MaskPlan::states(states.all_but(states.with_fact(Fact::Solid))).into_mask(states),
        thickness: input.thickness.max(1),
        pattern: input.pattern,
        shared: Arc::clone(&context.shared),
    };
    call.edit(region, hollow.into_operation())
})
.text("region.hollow")
.takes(Input::PARAMS);
