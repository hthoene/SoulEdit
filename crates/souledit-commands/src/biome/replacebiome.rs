//! `//replacebiome`: sets the biome where the region has certain others.

use std::sync::Arc;

use souledit_core::common::biome::BiomeId;
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::named::SetBiome;
use soulkit::arguments;
use soulkit::command::{Required, Switch};

use super::region;
use crate::blocks::{Biomes, OneBiome};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        from: MaskPlan = Required(Biomes),
        biome: BiomeId = Required(OneBiome),
        here: bool = Switch('p'),
    }
}

pub const COMMAND: Command = Command::with(&["/replacebiome"], "souledit.biome.replace", |given, call| {
        let input = Input::read(given)?;
        let region = region(call, input.here)?;
        let context = call.context()?;
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: Some(input.from.into_mask(&context.states)),
            pattern: Box::new(SetBiome(input.biome)),
            shared: Arc::clone(&context.shared),
        };
        call.edit(region, Operation::Block(Box::new(fill)))
    })
.text("biome.replacebiome")
.takes(Input::PARAMS);
