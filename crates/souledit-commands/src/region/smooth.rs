//! `//smooth`: evens out terrain.

use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Operation, Smooth, natural_ground};
use souledit_core::parse::Context;
use soulkit::arguments;
use soulkit::command::{Optional, Or};
use soulkit::command::kind::Whole;
use soulkit::message::Message;

use crate::blocks::BlockMask;
use crate::limits::Limit;
use crate::{Call, Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        iterations: u32 = Or(Whole(1_u32, 1_000), "1"),
        mask: Option<MaskPlan> = Optional(BlockMask),
    }
}

/// The number of passes if the sender may have that many.
pub fn checked_iterations(call: &Call<'_>, iterations: u32) -> Result<u32, Message> {
    let most = call.limits().get(Limit::Iterations);
    if u64::from(iterations) > most {
        return Err(Message::new("region.smooth.too-many").arg(most));
    }
    Ok(iterations)
}

/// Smooths the terrain in a box. `ground` is what counts as terrain.
pub fn smoothing(
    area: BlockBox,
    iterations: u32,
    ground: Option<MaskPlan>,
    context: &Context,
) -> Operation {
    let table = &context.states;
    let ground = ground.unwrap_or_else(|| natural_ground(table));
    Operation::Column(Box::new(Smooth::new(
        area,
        iterations,
        ground.into_mask(table),
        (table, Arc::clone(&context.shared)),
    )))
}

pub const COMMAND: Command = Command::with(&["/smooth"], "souledit.region.smooth", |given, call| {
        let region = call.region()?;
        let Input { iterations, mask } = Input::read(given)?;
        let iterations = checked_iterations(call, iterations)?;
        let operation = smoothing(region.shape.bounds(), iterations, mask, call.context()?);
        call.edit(region, operation)
    })
.text("region.smooth")
.takes(Input::PARAMS);
