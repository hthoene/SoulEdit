//! Input for tests and benchmarks of what looks at blocks.

use std::sync::Arc;

use super::{SimClock, SimWorld, states};
use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::nbt::{Compound, EncodedCompound, Tag};
use crate::common::pos::{BlockBox, BlockPos};
use crate::common::section::BlockEntity;
use crate::common::state::Fact;
use crate::common::testing::Rng;
use crate::parse::Context;

/// A world of the heights 0 to 47 with random blocks, some of them with data, and random biomes in
/// the box from -20 to 35, random light there, and the context of an edit there. Around it lies air.
#[allow(
    clippy::expect_used,
    reason = "the content is fixed; a mistake here fails every test"
)]
pub fn landscape(seed: u64) -> (SimWorld, Context) {
    let table = Arc::new(states());
    let state = |text: &str| table.parse(text).expect("a known state");
    let kinds = [
        "air",
        "air",
        "cave_air",
        "stone",
        "stone",
        "dirt",
        "red_wool",
        "water[level=2]",
        "oak_log[axis=x]",
        "oak_stairs[facing=east,half=top]",
        "spruce_stairs[facing=west]",
        "oak_fence[east=false]",
        "chest[facing=south]",
    ]
    .map(state);
    let mut rng = Rng::new(seed);
    let mut world = SimWorld::new(0..=2, state("air"), SimClock::default());
    for x in -20..=35 {
        for z in -20..=35 {
            for y in 0..48 {
                let at = BlockPos::new(x, y, z);
                let kind = kinds[rng.below(13) as usize];
                world.set_state(at, kind);
                if let Some(biome) = BiomeId::new(rng.below(3)) {
                    world.set_biome(at, biome);
                }
                if table.with_fact(Fact::BlockEntity).contains(kind) {
                    let place = Tag::IntArray(vec![x, y, z]);
                    let data = Compound::from_iter([(Box::from("place"), place)]);
                    let data = EncodedCompound::new(&data).expect("small data");
                    let block = at.index();
                    world.set_block_entity(at, BlockEntity { block, data });
                }
            }
        }
    }
    let mut rng = Rng::new(seed);
    for (x, z) in (-20..=35).flat_map(|x| (-20..=35).map(move |z| (x, z))) {
        for y in 0..48 {
            let [sky, block] = [(); 2].map(|()| u8::try_from(rng.below(16)).unwrap_or(0));
            world.set_light(BlockPos::new(x, y, z), sky, block);
        }
    }
    let biomes = BiomeTable::new(["minecraft:plains", "minecraft:desert", "mod:hills"]);
    let area = BlockBox::new(BlockPos::new(-3, 1, -2), BlockPos::new(30, 46, 29));
    let mut context = Context::new(table, Arc::new(biomes), area, seed);
    context.entity_types = Arc::new(["minecraft:squid".into(), "mod:squid".into()]);
    context.stamps = Some(Arc::default());
    (world, context)
}
