//! `//overlay`: covers the surface in the region.

use std::sync::Arc;

use souledit_core::common::state::Fact;
use souledit_core::op::{Operation, Overlay};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::Required;

use crate::{Command, SoulEdit};
use crate::blocks::BlockPattern;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
    }
}

pub const COMMAND: Command =
    Command::with(&["/overlay"], "souledit.region.overlay", |given, call| {
        let mut region = call.region()?;
        let context = call.context()?;
        let overlay = Overlay {
            shape: Arc::clone(&region.shape),
            air: context.states.with_fact(Fact::Air).clone(),
            pattern: Input::read(given)?.pattern,
            shared: Arc::clone(&context.shared),
        };
        let operation = Operation::Column(Box::new(overlay));
        region.shape = Arc::new(operation.bounds());
        call.edit(region, operation)
    })
    .text("region.overlay")
    .takes(Input::PARAMS);
