//! `//generatebiome`: sets the biome in a shape by a formula.

use souledit_core::common::biome::BiomeId;
use souledit_core::expr::Variables;
use souledit_core::pattern::named::SetBiome;
use soulkit::arguments;
use soulkit::command::{Required, Switch};

use super::formula::{Given, generate};
use crate::blocks::OneBiome;
use crate::expression::{Coordinates, Formula};
use crate::{Command, SoulEdit};

const VARIABLES: Variables<'static> = Variables {
    names: &["x", "y", "z"],
    world: true,
};

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input for SoulEdit {
        hollow: bool = Switch('h'),
        world: bool = Switch('r'),
        placement: bool = Switch('o'),
        center: bool = Switch('c'),
        biome: BiomeId = Required(OneBiome),
        expression: String = Required(Formula(VARIABLES)),
    }
}

pub const COMMAND: Command = Command::with(
    &["/generatebiome", "/genbiome", "/gb"],
    "souledit.generation.biome",
    |given, call| {
        let input = Input::read(given)?;
        let typed = Given {
            expression: input.expression,
            coordinates: Coordinates {
                world: input.world,
                placement: input.placement,
                center: input.center,
            },
            is_hollow: input.hollow,
        };
        generate(call, &typed, Box::new(SetBiome(input.biome)), None)
    },
)
.text("generation.generatebiome")
.takes(Input::PARAMS);
