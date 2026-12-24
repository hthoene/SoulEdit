//! `//caves`: digs a network of caves into the selection.

use std::sync::Arc;

use souledit_core::common::state::{Fact, StateSet, StateTable};
use souledit_core::op::{
    CaveNetwork, Caves, MAX_CAVE_PARTS, MAX_CAVE_SIZE, MAX_CAVES, Operation,
};
use soulkit::arguments;
use soulkit::command::Preset;
use soulkit::command::kind::{Decimal, Whole};
use soulkit::message::Message;

use crate::blocks::{named_states, states_of};
use crate::clipboard::air;
use crate::ores::HEIGHTS;
use crate::{Command, SoulEdit};

/// Blocks that hold water without a property that says so.
const IN_WATER: [&str; 5] = [
    "bubble_column",
    "kelp",
    "kelp_plant",
    "seagrass",
    "tall_seagrass",
];

arguments! {
    struct Input for SoulEdit {
        size: u32 = Preset(Whole(1, MAX_CAVE_SIZE), "8", "caves-size", "How many chunks a cave of //caves can lead away from its start."),
        frequency: u32 = Preset(Whole(0, MAX_CAVES), "40", "caves-frequency", "The most caves of //caves that start in a chunk; mostly there are far fewer."),
        rarity: u32 = Preset(Whole(1, 10_000), "7", "caves-rarity", "Caves of //caves start in one of so many chunks."),
        min_y: i32 = Preset(Whole(HEIGHTS.0, HEIGHTS.1), "8", "caves-min-y", "The lowest height of the caves of //caves."),
        max_y: i32 = Preset(Whole(HEIGHTS.0, HEIGHTS.1), "127", "caves-max-y", "The highest height of the caves of //caves."),
        systems: u32 = Preset(Whole(0, MAX_CAVE_PARTS), "1", "caves-systems", "The rooms of a cave system of //caves."),
        system_rarity: f64 = Preset(Decimal(0.0, 100.0), "25", "caves-system-rarity", "How many percent of the caves of //caves are systems: rooms with several tunnels."),
        pocket_rarity: f64 = Preset(Decimal(0.0, 100.0), "0", "caves-pocket-rarity", "How many percent of the other caves of //caves are pockets: groups of short tunnels."),
        pocket_min: u32 = Preset(Whole(0, MAX_CAVE_PARTS), "0", "caves-pocket-min", "The fewest tunnels of a pocket of //caves."),
        pocket_max: u32 = Preset(Whole(0, MAX_CAVE_PARTS), "3", "caves-pocket-max", "The most tunnels of a pocket of //caves."),
    }
}

/// Water, lava and all that holds water.
fn wet(table: &StateTable) -> StateSet {
    let is_waterlogged = |state| {
        let block = table.block_of(state)?;
        let property = block.property("waterlogged")?;
        Some(block.value(state, property)? == "true")
    };
    let mut wet: StateSet = table
        .states()
        .filter(|&state| is_waterlogged(state) == Some(true))
        .collect();
    wet.unite(table.with_fact(Fact::Liquid));
    wet.unite(&states_of(table, &IN_WATER));
    wet
}

pub const COMMAND: Command = Command::with(&["/caves"], "souledit.generation.caves", |given, call| {
    let input = Input::read(given)?;
    let region = call.region()?;
    let context = call.context()?;
    let table = &context.states;
    // Air is there already.
    let mut kept = table.with_fact(Fact::Air).clone();
    for name in &call.settings.caves.keep {
        let states = named_states(table, name);
        let unknown = || Message::new("common.config.unknown-block").arg(name.as_str());
        kept.unite(&states.ok_or_else(unknown)?);
    }
    let caves = Caves {
        shape: Arc::clone(&region.shape),
        network: CaveNetwork {
            size: input.size,
            frequency: input.frequency,
            rarity: input.rarity,
            heights: input.min_y.min(input.max_y)..=input.min_y.max(input.max_y),
            systems: input.systems,
            system_percent: input.system_rarity,
            pocket_percent: input.pocket_rarity,
            pocket: input.pocket_min.min(input.pocket_max)..=input.pocket_min.max(input.pocket_max),
        },
        kept,
        wet: wet(table),
        air: air(table)?,
        random: context.random(),
    };
    call.edit(region, Operation::Column(Box::new(caves)))
})
.text("generation.caves")
.takes(Input::PARAMS);
