//! `#spread`: shifts each block at random.

use crate::common::biome::BiomeId;
use crate::common::pos::{BlockBox, BlockIndex, ChunkPos, SECTION_BLOCKS};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockEntity, BlockSet, SectionContent};
use crate::common::state::StateId;
use crate::parse::{MAX_DISTANCE, Named};
use crate::pattern::scattered::Grid;
use crate::transform::{Changes, Transform, TransformPlan};
use crate::world::OldWorld;

pub const NAMED: Named<TransformPlan> = Named {
    names: &["#spread"],
    usage: "[dx][dy][dz][transform]",
    example: "#spread[3][0][3]",
    text: "transform.spread",
    parse: |reader| {
        let mut distances = [0; 3];
        for distance in &mut distances {
            *distance = reader.bracket(|r| r.integer(0..=MAX_DISTANCE))?;
        }
        Ok(TransformPlan::one(Spread {
            distances,
            grid: distances.map(Grid::new),
            random: reader.context().random(),
        }))
    },
};

/// It goes from the changes to where they land. Of two that land on the same block the one from
/// further up wins, then the one from further south, then from further east.
#[derive(Debug)]
struct Spread {
    distances: [i32; 3],
    grid: [Grid; 3],
    random: PositionRandom,
}

/// Which change each block of some sections has got: the place of the source as seen from the block, 0 without one.
struct Winners(Vec<u32>);

impl Winners {
    fn new(sections: usize) -> Self {
        Self(vec![0; sections * SECTION_BLOCKS])
    }

    /// The place of a block of a section.
    const fn place(section: usize, block: BlockIndex) -> usize {
        section * SECTION_BLOCKS + block.get()
    }

    /// Whether a change is the one from the highest place so far.
    fn wins(&mut self, place: usize, change: u32) -> bool {
        let wins = change > self.0[place];
        if wins {
            self.0[place] = change;
        }
        wins
    }
}

impl Spread {
    fn grown(&self, of: &BlockBox) -> BlockBox {
        let back = self.distances.map(|by| -by);
        BlockBox::new(of.min().offset(back), of.max().offset(self.distances))
    }

    /// Calls `each` for every block of `set` that lands in the chunk: with the block, the number of the
    /// section it lands in, the block there and a number that is higher for sources that win.
    fn land(
        &self,
        (at, lowest, sections): (ChunkPos, i32, usize),
        from: crate::common::pos::SectionPos,
        set: &BlockSet,
        mut each: impl FnMut(BlockIndex, usize, BlockIndex, u32),
    ) {
        let [x, y, z] = &self.grid;
        for block in set.iter() {
            let own = from.block(block);
            let random = self.random.at(own);
            let step = [x.step(random), y.step(random >> 21), z.step(random >> 42)];
            let to = own.offset(step);
            let there = to.section();
            if there.chunk() != at {
                continue;
            }
            let Some(section) = usize::try_from(there.y - lowest)
                .ok()
                .filter(|&section| section < sections)
            else {
                continue;
            };
            // How far the source lies above, south and east of the block: 0 to 256 each.
            let [x, y, z] =
                std::array::from_fn(|axis| (self.distances[axis] - step[axis]).unsigned_abs());
            each(block, section, to.index(), 1 + (y << 18 | z << 9 | x));
        }
    }
}

impl Transform for Spread {
    fn target(&self, of: &BlockBox) -> BlockBox {
        self.grown(of)
    }

    fn source(&self, of: &BlockBox) -> BlockBox {
        self.grown(of)
    }

    fn farthest(&self, _: &BlockBox) -> u32 {
        let [x, y, z] = self.distances.map(i32::unsigned_abs);
        x.max(y).max(z)
    }

    fn gather(
        &self,
        at: ChunkPos,
        from: &Changes,
        _: &dyn OldWorld,
        new: &mut [SectionContent],
    ) {
        let (Some(first), Some(last)) = (new.first(), new.last()) else {
            return;
        };
        let landing = (at, first.y, new.len());
        let (low, high) = (at.section(first.y).bounds(), at.section(last.y).bounds());
        let near = self.grown(&BlockBox::new(low.min(), high.max()));
        let mut buffer = SectionContent::keep(0);
        let mut winners = Winners::new(new.len());
        let mut biome_winners = None;
        let mut with_data = Vec::new();
        for (there, packed) in from.sections() {
            let near = BlockSet::from_box(there, &near);
            if near.is_empty() {
                continue;
            }
            packed.unpack_into(&mut buffer);
            let mut set = buffer.blocks.blocks_where(|state| state != StateId::KEEP);
            set.intersect(&near);
            self.land(landing, there, &set, |block, section, to, change| {
                if winners.wins(Winners::place(section, to), change) {
                    new[section].blocks.set(to, buffer.blocks.get(block));
                }
            });
            if !packed.entities.is_empty() {
                let of_data = packed.entities.iter().map(|entity| entity.block);
                let mut of_data: BlockSet = of_data.collect();
                of_data.intersect(&set);
                self.land(landing, there, &of_data, |block, section, to, change| {
                    let mut entities = packed.entities.iter();
                    if let Some(entity) = entities.find(|entity| entity.block == block) {
                        with_data.push((section, to, change, entity));
                    }
                });
            }
            if let Some(biomes) = &buffer.biomes {
                let winners = biome_winners.get_or_insert_with(|| Winners::new(new.len()));
                let mut set = biomes.blocks_where(|biome| biome != BiomeId::KEEP);
                set.intersect(&near);
                self.land(landing, there, &set, |block, section, to, change| {
                    if winners.wins(Winners::place(section, to), change) {
                        new[section].biomes_mut().set(to, biomes.get(block));
                    }
                });
            }
        }
        for (section, block, change, entity) in with_data {
            if winners.0[Winners::place(section, block)] == change {
                let data = entity.data.clone();
                new[section].block_entities.push(BlockEntity { block, data });
            }
        }
    }
}
