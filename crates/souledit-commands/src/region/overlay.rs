//! `//overlay`: covers the surface in the region.

use std::sync::Arc;

use souledit_core::common::state::Fact;
use souledit_core::op::{Cover, Operation, Overlay};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::Required;

use crate::blocks::BlockPattern;
use crate::{Answer, Call, Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
    }
}

/// Puts a pattern on the highest block of each column of the region, or in its place.
pub fn covering(call: &Call<'_>, cover: Cover, pattern: Box<dyn Pattern>) -> Answer {
    let mut region = call.region()?;
    let context = call.context()?;
    let overlay = Overlay {
        shape: Arc::clone(&region.shape),
        air: context.states.with_fact(Fact::Air).clone(),
        cover,
        pattern,
        shared: Arc::clone(&context.shared),
    };
    let operation = Operation::Column(Box::new(overlay));
    region.shape = Arc::new(operation.bounds());
    call.edit(region, operation)
}

pub const COMMAND: Command =
    Command::with(&["/overlay"], "souledit.region.overlay", |given, call| {
        covering(call, Cover::OnTop, Input::read(given)?.pattern)
    })
    .text("region.overlay")
    .takes(Input::PARAMS);
