//! `//snowsmooth`: evens out terrain and shows its heights with layers of snow.

use std::sync::Arc;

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

pub const COMMAND: Command = Command::with(
    &["/snowsmooth"],
    "souledit.region.snowsmooth",
    |given, call| {
        let region = call.region()?;
        let input = Input::read(given)?;
        let iterations = checked_iterations(call, input.iterations)?;
        let context = call.context()?;
        let table = &context.states;
        let ground = input.mask.unwrap_or_else(|| snowy_ground(table));
        let smooth = Smooth::new(
            region.shape.bounds(),
            iterations,
            ground.into_mask(table),
            (table, Arc::clone(&context.shared)),
        );
        let smooth = smooth.with_snow(input.blocks.unwrap_or(BLOCKS), table);
        let smooth = smooth.ok_or_else(|| Message::new("common.starting"))?;
        call.edit(region, Operation::Column(Box::new(smooth)))
    },
)
.text("region.snowsmooth")
.takes(Input::PARAMS);
