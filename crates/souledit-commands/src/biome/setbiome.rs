//! `//setbiome`: sets the biome of the region.

use std::sync::Arc;

use souledit_core::common::biome::BiomeId;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::named::SetBiome;
use soulkit::arguments;
use soulkit::command::{Required, Switch};

use super::region;
use crate::blocks::OneBiome;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        biome: BiomeId = Required(OneBiome),
        here: bool = Switch('p'),
    }
}

pub const COMMAND: Command = Command::with(&["/setbiome"], "souledit.biome.set", |given, call| {
        let input = Input::read(given)?;
        let region = region(call, input.here)?;
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: None,
            pattern: Box::new(SetBiome(input.biome)),
            shared: Arc::clone(&call.context()?.shared),
        };
        call.edit(region, Operation::Block(Box::new(fill)))
    })
.text("biome.setbiome")
.takes(Input::PARAMS);
