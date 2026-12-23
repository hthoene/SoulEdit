//! `$plains`: blocks in a biome, or in one of several.

use crate::common::biome::BiomeId;
use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::mask::{Mask, MaskPlan};
use crate::op::Reach;
use crate::parse::Named;
use crate::world::OldWorld;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["$"],
    usage: "biome",
    example: "$plains",
    text: "pattern-mask.mask.biome",
    parse: |reader| Ok(MaskPlan::other(InBiomes(vec![reader.biome()?]))),
};

/// The blocks in one of these biomes.
#[derive(Debug)]
pub struct InBiomes(pub Vec<BiomeId>);

impl Mask for InBiomes {
    fn reach(&self) -> Reach {
        Reach {
            biomes: true,
            ..Reach::NONE
        }
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        let biomes = old.section(at).and_then(|s| s.biomes.as_ref());
        set.intersect(&biomes.map_or(BlockSet::EMPTY, |b| {
            b.blocks_where(|biome| self.0.contains(&biome))
        }));
    }
}
