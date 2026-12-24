//! `//snowsmooth`: evens out terrain and shows its heights with layers of snow.

use std::sync::Arc;

use souledit_core::common::context::Context;
use souledit_core::common::pos::BlockBox;
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Operation, Smooth, snowy_ground};
use soulkit::arguments;
use soulkit::command::kind::Whole;
use soulkit::command::{Or, Setting};
use soulkit::message::Message;

use super::checked_iterations;
use crate::blocks::BlockMask;
use crate::{Command, SoulEdit};

/// Blocks of snow below the layers, if none are given.
const BLOCKS: u32 = 1;

arguments! {
    struct Input for SoulEdit {
        iterations: u32 = Or(Whole(1_u32, 1_000), "1"),
        blocks: Option<u32> = Setting('l', Whole(0_u32, 1_000)),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

/// Smooths the terrain in a box and shows its heights with snow: so many blocks of it below the
/// layers, on what matches the mask.
pub fn snow_smoothing(
    area: BlockBox,
    iterations: u32,
    (blocks, mask): (Option<u32>, Option<MaskPlan>),
    context: &Context,
) -> Result<Operation, Message> {
    let table = &context.states;
    let ground = mask.unwrap_or_else(|| snowy_ground(table));
    let shared = Arc::clone(&context.shared);
    let smooth = Smooth::new(area, iterations, ground.into_mask(table), (table, shared));
    let smooth = smooth.with_snow(blocks.unwrap_or(BLOCKS), table);
    let smooth = smooth.ok_or_else(|| Message::new("common.starting"))?;
    Ok(Operation::Column(Box::new(smooth)))
}

pub const COMMAND: Command = Command::with(
    &["/snowsmooth"],
    "souledit.region.snowsmooth",
    |given, call| {
        let region = call.region()?;
        let input = Input::read(given)?;
        let iterations = checked_iterations(call, input.iterations)?;
        let snow = (input.blocks, input.mask);
        let area = region.shape.bounds();
        let operation = snow_smoothing(area, iterations, snow, call.context()?)?;
        call.edit(region, operation)
    },
)
.text("region.snowsmooth")
.takes(Input::PARAMS);
