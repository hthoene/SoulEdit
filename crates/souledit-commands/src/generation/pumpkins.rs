//! `/pumpkins`: pumpkin patches around you.

use std::sync::Arc;

use souledit_core::common::state::{Fact, StateId, StateTable};
use souledit_core::op::{Operation, Pumpkins};
use soulkit::arguments;
use soulkit::command::Preset;
use soulkit::command::kind::Whole;
use soulkit::message::Message;

use super::building::square;
use crate::blocks::named_states;
use crate::{Command, SoulEdit};

/// Plants that give way, besides air.
const SMALL_PLANTS: [&str; 2] = ["short_grass", "fern"];

/// Each place gets one of these.
const KINDS: [&str; 10] = [
    "pumpkin",
    "pumpkin",
    "pumpkin",
    "pumpkin",
    "pumpkin",
    "pumpkin",
    "carved_pumpkin[facing=north]",
    "carved_pumpkin[facing=south]",
    "carved_pumpkin[facing=west]",
    "carved_pumpkin[facing=east]",
];
use crate::sizes::within_radius;

arguments! {
    struct Input for SoulEdit {
        size: u32 = Preset(within_radius(Whole(0_u32, 1_000_000)), "10", "pumpkins-size", "How far around you /pumpkins plants, in blocks."),
    }
}

fn state(table: &StateTable, text: &str) -> Result<StateId, Message> {
    let unknown = |_| Message::new("generation.pumpkins.missing").arg(text);
    table.parse(text).map_err(unknown)
}

pub const COMMAND: Command =
    Command::with(&["pumpkins"], "souledit.generation.pumpkins", |given, call| {
        let mut region = square(call, Input::read(given)?.size)?;
        let context = call.context()?;
        let table = &context.states;
        let mut free = table.with_fact(Fact::Air).clone();
        for plant in SMALL_PLANTS {
            free.unite(&named_states(table, plant).unwrap_or_default());
        }
        let kinds = KINDS.iter().map(|text| state(table, text));
        let operation = Operation::placement(Pumpkins {
            shape: Arc::clone(&region.shape),
            density: call.settings.plants.pumpkin_density,
            ground: named_states(table, "grass_block").unwrap_or_default(),
            firm: table.with_fact(Fact::FullCube).clone(),
            free,
            pumpkins: kinds.collect::<Result<_, _>>()?,
            // Without a trunk near them others would fall off.
            leaves: state(table, "oak_leaves[persistent=true]")?,
            random: context.random(),
        });
        region.shape = Arc::new(operation.bounds());
        call.edit(region, operation)
    })
    .text("generation.pumpkins")
    .takes(Input::PARAMS);
