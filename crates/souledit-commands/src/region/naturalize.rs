//! `//naturalize`: turns the ground of the region into grass, dirt and stone.

use std::sync::Arc;

use souledit_core::common::state::{Fact, StateSet};
use souledit_core::op::{Naturalize, Operation};
use soulkit::message::Message;

use crate::Command;
use crate::blocks::named_states;

pub const COMMAND: Command =
    Command::with(&["/naturalize"], "souledit.region.naturalize", |_, call| {
        let region = call.region()?;
        let table = &call.context()?.states;
        let mut ground = StateSet::new();
        for name in &call.settings.naturalize.ground {
            let states = named_states(table, name);
            ground.unite(&states.ok_or_else(|| {
                Message::new("region.naturalize.unknown-ground").arg(name.as_str())
            })?);
        }
        let state = |name| {
            let state = table.find(name).map(|id| table.block(id).default_state());
            state.ok_or_else(|| Message::new("common.starting"))
        };
        let mut covering = table.with_fact(Fact::Solid).clone();
        covering.unite(table.with_fact(Fact::Liquid));
        let naturalize = Naturalize {
            shape: Arc::clone(&region.shape),
            ground,
            covering,
            grass: state("minecraft:grass_block")?,
            soil: state("minecraft:dirt")?,
            stone: state("minecraft:stone")?,
        };
        call.edit(region, Operation::Column(Box::new(naturalize)))
    })
    .text("region.naturalize");
