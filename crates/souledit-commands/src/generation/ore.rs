//! `//ore`: veins in the selection.

use std::sync::Arc;

use souledit_core::mask::MaskPlan;
use souledit_core::op::{Lode, MAX_ATTEMPTS, MAX_ORE_SIZE, Operation, Ores};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::{Decimal, Whole};

use crate::blocks::{BlockMask, BlockPattern};
use crate::edit::Region;
use crate::ores::HEIGHTS;
use crate::{Answer, Call, Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        mask: MaskPlan = Required(BlockMask),
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        size: u32 = Required(Whole(1, MAX_ORE_SIZE)),
        frequency: u32 = Required(Whole(0, MAX_ATTEMPTS)),
        rarity: f64 = Required(Decimal(0.0, 100.0)),
        min_y: i32 = Required(Whole(HEIGHTS.0, HEIGHTS.1)),
        max_y: i32 = Required(Whole(HEIGHTS.0, HEIGHTS.1)),
    }
}

/// Puts veins into a region.
pub fn mine(call: &Call<'_>, region: Region, lodes: Vec<Lode>) -> Answer {
    let context = call.context()?;
    let ores = Ores {
        shape: Arc::clone(&region.shape),
        lodes,
        random: context.random(),
        shared: Arc::clone(&context.shared),
    };
    call.edit(region, Operation::Column(Box::new(ores)))
}

pub const COMMAND: Command = Command::with(&["/ore"], "souledit.generation.ore", |given, call| {
        let input = Input::read(given)?;
        let lode = Lode {
            mask: input.mask.into_mask(&call.context()?.states),
            pattern: input.pattern,
            size: input.size,
            attempts: input.frequency,
            percent: input.rarity,
            heights: input.min_y.min(input.max_y)..=input.min_y.max(input.max_y),
        };
        mine(call, call.region()?, vec![lode])
    })
    .text("generation.ore")
    .takes(Input::PARAMS);
