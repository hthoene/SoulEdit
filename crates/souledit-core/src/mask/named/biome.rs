//! `$plains`: blocks in a biome.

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
    parse: |reader| Ok(MaskPlan::other(InBiome(reader.biome()?))),
};

#[derive(Debug)]
struct InBiome(BiomeId);

impl Mask for InBiome {
    fn reach(&self) -> Reach {
        Reach {
            biomes: true,
            ..Reach::NONE
        }
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        let biomes = old.section(at).and_then(|s| s.biomes.as_ref());
        set.intersect(&biomes.map_or(BlockSet::EMPTY, |b| b.blocks_of(self.0)));
    }
}
