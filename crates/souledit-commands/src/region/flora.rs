//! `//flora`: plants grass, flowers and desert plants in the region.

use std::sync::Arc;

use souledit_core::common::state::{Fact, StateId, StateSet, StateTable};
use souledit_core::op::{Bed, Flora, Operation};
use soulkit::arguments;
use soulkit::command::Preset;
use soulkit::command::kind::Decimal;

use crate::blocks::named_states;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        density: f64 = Preset(Decimal(0.0, 100.0), "10", "flora-density", "In how many percent of the columns //flora plants something."),
    }
}

const FLOWERS: &str = "minecraft:small_flowers";
const CACTUS: &str = "minecraft:cactus";

/// Plants, each with how often it comes in relation to the others.
type Plants = &'static [(&'static str, u32)];

/// What grows on which ground besides grass.
const BEDS: &[(&str, Plants)] = &[
    (
        "#minecraft:sand",
        &[(CACTUS, 1), ("minecraft:dead_bush", 2)],
    ),
    (
        "minecraft:crimson_nylium",
        &[
            ("minecraft:crimson_roots", 6),
            ("minecraft:crimson_fungus", 2),
            ("minecraft:warped_fungus", 1),
        ],
    ),
    (
        "minecraft:warped_nylium",
        &[
            ("minecraft:warped_roots", 4),
            ("minecraft:nether_sprouts", 3),
            ("minecraft:warped_fungus", 2),
            ("minecraft:crimson_fungus", 1),
        ],
    ),
];

fn plant(table: &StateTable, name: &str) -> Option<StateId> {
    Some(table.block(table.find(name)?).default_state())
}

/// Grass with ferns, and all flowers equally often, except some.
fn meadow(table: &StateTable, left_out: &[String]) -> Vec<(StateId, u32)> {
    let flowers = table.tag(FLOWERS).unwrap_or_default().iter();
    let flowers = flowers.map(|&id| table.block(id));
    let flowers = flowers.filter(|block| !left_out.iter().any(|name| name == block.name()));
    let mut plants: Vec<_> = flowers.map(|block| (block.default_state(), 2)).collect();
    let count = u32::try_from(plants.len()).unwrap_or(1).max(1);
    let green = [
        ("minecraft:short_grass", 4 * count),
        ("minecraft:fern", count),
    ];
    plants.extend(green.iter().filter_map(|&(name, share)| Some((plant(table, name)?, share))));
    plants
}

fn beds(table: &StateTable, left_out: &[String]) -> Vec<Bed> {
    let states = |name| named_states(table, name).unwrap_or_default();
    let mut beds = vec![Bed {
        ground: states("minecraft:grass_block"),
        plants: meadow(table, left_out),
    }];
    beds.extend(BEDS.iter().map(|&(ground, plants)| {
        let known = |&(name, share): &(&str, u32)| Some((plant(table, name)?, share));
        Bed {
            ground: states(ground),
            plants: plants.iter().filter_map(known).collect(),
        }
    }));
    beds
}

pub const COMMAND: Command = Command::with(&["/flora"], "souledit.region.flora", |given, call| {
    let mut region = call.region()?;
    let density = Input::read(given)?.density;
    let context = call.context()?;
    let table = &context.states;
    let mut blocking = table.with_fact(Fact::Solid).clone();
    blocking.unite(&named_states(table, "minecraft:lava").unwrap_or_default());
    let lonely: StateSet = named_states(table, CACTUS).unwrap_or_default();
    let flora = Flora {
        shape: Arc::clone(&region.shape),
        air: table.with_fact(Fact::Air).clone(),
        density,
        beds: beds(table, &call.settings.plants.left_out),
        lonely,
        blocking,
        random: context.random(),
    };
    let operation = Operation::Column(Box::new(flora));
    region.shape = Arc::new(operation.bounds());
    call.edit(region, operation)
})
.text("region.flora")
.takes(Input::PARAMS);
