//! `$desert`: another biome, while the block stays.

use crate::common::biome::BiomeId;
use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::op::Reach;
use crate::parse::{Named, Reader};
use crate::pattern::{Pattern, PatternPlan};
use crate::world::OldWorld;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["$", "#biome"],
    usage: "biome",
    example: "$plains",
    text: "pattern-mask.pattern.biome",
    parse: |reader| {
        let biome = match reader.optional_bracket(Reader::biome)? {
            Some(biome) => biome,
            None => reader.biome()?,
        };
        Ok(PatternPlan::other(SetBiome(biome)))
    },
};

/// Sets the biome of each block.
#[derive(Clone, Copy, Debug)]
pub struct SetBiome(pub BiomeId);

impl Pattern for SetBiome {
    fn reach(&self) -> Reach {
        // The old ones, for the history.
        Reach {
            biomes: true,
            ..Reach::NONE
        }
    }

    fn fill(&self, _: SectionPos, _: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        new.biomes_mut().fill_set(set, self.0);
    }
}
