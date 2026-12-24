//! Veins of ore: `//ore`, `//ores`.

use std::ops::RangeInclusive;
use std::sync::Arc;

use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::mask::Mask;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// The most blocks of a vein.
pub const MAX_ORE_SIZE: u32 = 1_000;
/// The most veins that may start in a chunk.
pub const MAX_ATTEMPTS: u32 = 1_000;

/// Veins are so many times as long as they are thick.
const STRETCH: f64 = 2.0;

/// Puts veins into the blocks of a shape. Where they lie depends only on the seed, so each chunk
/// finds the parts of its neighbours' veins by itself.
#[derive(Debug)]
pub struct Ores {
    /// Where.
    pub shape: Arc<dyn Shape>,
    /// What. Later ones lie over earlier ones.
    pub lodes: Vec<Lode>,
    /// Decides about places and directions.
    pub random: PositionRandom,
    /// That of the context the masks and patterns were read with.
    pub shared: Arc<Shared>,
}

/// One kind of vein.
#[derive(Debug)]
pub struct Lode {
    /// The blocks it can replace.
    pub mask: Box<dyn Mask>,
    /// What it consists of.
    pub pattern: Box<dyn Pattern>,
    /// The blocks of a vein, at most [`MAX_ORE_SIZE`].
    pub size: u32,
    /// How often one may start in a chunk, at most [`MAX_ATTEMPTS`].
    pub attempts: u32,
    /// In how many of 100 cases it does.
    pub percent: f64,
    /// The heights it keeps to.
    pub heights: RangeInclusive<i32>,
}

/// A vein: the blocks nearest to its middle, distances along its direction counting less.
struct Vein {
    middle: [f64; 3],
    direction: [f64; 3],
}

/// A number from 0 up to but not including 1 from 32 random bits.
#[allow(clippy::cast_possible_truncation, reason = "the half that is meant")]
pub(super) fn share(bits: u64) -> f64 {
    f64::from(bits as u32) / 4_294_967_296.0
}

impl Vein {
    /// The vein that starts in a chunk with this number, if there is one.
    fn new(lode: &Lode, chunk: ChunkPos, number: u32, random: PositionRandom) -> Option<Self> {
        let number = i32::try_from(number).ok()?;
        let throw = |which: i32| random.at(BlockPos::new(chunk.x, number * 4 + which, chunk.z));
        let (first, second, third) = (throw(0), throw(1), throw(2));
        if share(first) * 100.0 >= lode.percent {
            return None;
        }
        let corner = chunk.section(0).bounds().min();
        let (low, high) = (
            f64::from(*lode.heights.start()),
            f64::from(*lode.heights.end()),
        );
        let middle = [
            f64::from(corner.x) + share(second) * 16.0,
            low + share(first >> 32) * (high - low + 1.0),
            f64::from(corner.z) + share(second >> 32) * 16.0,
        ];
        // Evenly over all directions.
        let up = share(third) * 2.0 - 1.0;
        let (sin, cos) = (share(third >> 32) * std::f64::consts::TAU).sin_cos();
        let flat = (1.0 - up * up).sqrt();
        Some(Self {
            middle,
            direction: [flat * cos, up, flat * sin],
        })
    }

    /// The blocks of the vein, the nearest first, in `into`. `radius` is that of [`Lode`].
    fn blocks(&self, size: u32, radius: f64, into: &mut Vec<(f64, BlockPos)>) {
        into.clear();
        #[allow(clippy::cast_possible_truncation, reason = "inside the world")]
        let [low, high] = [-1.0, 1.0].map(|sign| {
            self.middle
                .map(|middle| (middle + sign * radius * STRETCH).floor() as i32)
        });
        for y in low[1]..=high[1] {
            for z in low[2]..=high[2] {
                for x in low[0]..=high[0] {
                    let away = [(x, 0), (y, 1), (z, 2)]
                        .map(|(at, axis)| f64::from(at) + 0.5 - self.middle[axis]);
                    let square: f64 = away.iter().map(|by| by * by).sum();
                    let along: f64 = away.iter().zip(self.direction).map(|(a, b)| a * b).sum();
                    let distance = square - along * along * (1.0 - 1.0 / (STRETCH * STRETCH));
                    if distance <= radius * radius {
                        into.push((distance, BlockPos::new(x, y, z)));
                    }
                }
            }
        }
        into.sort_unstable_by(|(one, a), (two, b)| {
            one.total_cmp(two)
                .then_with(|| (a.x, a.y, a.z).cmp(&(b.x, b.y, b.z)))
        });
        into.truncate(size as usize);
    }
}

impl Lode {
    /// The thickness of an ellipsoid that surely holds the blocks of a vein.
    fn radius(&self) -> f64 {
        let volume = f64::from(self.size.clamp(1, MAX_ORE_SIZE));
        let even = (volume * 3.0 / (4.0 * std::f64::consts::PI * STRETCH)).cbrt();
        // One more than half the diagonal of a block, so that no block at the edge is missing.
        even + 1.0
    }

    /// The blocks of all its veins in the sections of a chunk, of which `lowest` is the first.
    fn find(
        &self,
        at: ChunkPos,
        random: PositionRandom,
        lowest: i32,
        sets: &mut [BlockSet],
        scratch: &mut Vec<(f64, BlockPos)>,
    ) {
        let radius = self.radius();
        let reach = radius * STRETCH;
        #[allow(clippy::cast_possible_truncation, reason = "at most twenty blocks")]
        let around = (reach / 16.0).ceil() as i32;
        let here = at.section(lowest).bounds().min();
        let (low_x, low_z) = (f64::from(here.x) - reach, f64::from(here.z) - reach);
        let width = 16.0 + 2.0 * reach;
        for (dx, dz) in (-around..=around).flat_map(|x| (-around..=around).map(move |z| (x, z))) {
            let start = ChunkPos::new(at.x.saturating_add(dx), at.z.saturating_add(dz));
            for number in 0..self.attempts.min(MAX_ATTEMPTS) {
                let Some(vein) = Vein::new(self, start, number, random) else {
                    continue;
                };
                let [x, _, z] = vein.middle;
                if !(0.0..=width).contains(&(x - low_x)) || !(0.0..=width).contains(&(z - low_z)) {
                    continue;
                }
                vein.blocks(self.size, radius, scratch);
                for &(_, block) in scratch.iter() {
                    let section = block.section();
                    let place = usize::try_from(section.y - lowest).ok();
                    if section.chunk() == at
                        && self.heights.contains(&block.y)
                        && let Some(set) = place.and_then(|place| sets.get_mut(place))
                    {
                        set.insert(block.index());
                    }
                }
            }
        }
    }
}

impl ColumnOperation for Ores {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let chunks = self.shape.chunks()?;
        super::is_sparse(&self.shape.bounds(), chunks.len()).then_some(chunks)
    }

    fn reach(&self) -> Reach {
        self.lodes.iter().fold(Reach::NONE, |reach, lode| {
            reach.and(lode.mask.reach()).and(lode.pattern.reach())
        })
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let Some(lowest) = new.first().map(|section| section.y) else {
            return;
        };
        let mut sets = vec![BlockSet::EMPTY; new.len()];
        let mut scratch = Vec::new();
        for (number, lode) in (0..).zip(&self.lodes) {
            sets.fill(BlockSet::EMPTY);
            let random = self.random.branch(number);
            lode.find(at, random, lowest, &mut sets, &mut scratch);
            for (section, set) in new.iter_mut().zip(&mut sets) {
                let at = at.section(section.y);
                if set.is_empty() {
                    continue;
                }
                set.intersect(&self.shape.blocks_in(at));
                lode.mask.retain(at, old, set);
                if !set.is_empty() {
                    lode.pattern.fill(at, old, set, section);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::BlockIndex;
    use crate::pattern::Single;
    use crate::sim::{SimClock, SimWorld, states};

    fn veins(size: u32, attempts: u32, percent: f64, seed: u64) -> Vec<BlockPos> {
        let table = states();
        let [stone, ore, dirt] = ["stone", "red_wool", "dirt"].map(|s| table.parse(s).unwrap());
        let mut world = SimWorld::new(0..=5, stone, SimClock::default());
        for x in -8..40 {
            world.set_state(BlockPos::new(x, 40, 3), dirt);
        }
        let area = BlockBox::new(BlockPos::new(-37, 9, -20), BlockPos::new(41, 80, 39));
        let context = crate::parse::Context::new(
            Arc::new(table),
            Arc::new(crate::common::biome::BiomeTable::new(["minecraft:plains"])),
            area,
            seed,
        );
        let ores = Ores {
            shape: Arc::new(area),
            lodes: vec![Lode {
                mask: crate::mask::parse("stone", &context).unwrap(),
                pattern: Box::new(Single(ore)),
                size,
                attempts,
                percent,
                heights: 20..=60,
            }],
            random: PositionRandom::new(seed),
            shared: Arc::default(),
        };
        let mut found = Vec::new();
        for chunk in area.chunks() {
            let mut new: Vec<_> = area.section_heights().map(SectionContent::keep).collect();
            ores.compute(chunk, &world, &mut new);
            for section in &new {
                let at = chunk.section(section.y);
                let blocks = BlockIndex::all().filter(|&block| section.blocks.get(block) == ore);
                found.extend(blocks.map(|block| at.block(block)));
            }
        }
        for &at in &found {
            assert!(area.contains(at) && (20..=60).contains(&at.y));
            assert_eq!(world.state(at), Some(stone));
        }
        found
    }

    #[test]
    fn veins_have_their_size_and_number() {
        // About 18 chunks of area, a bit less because of edges and overlaps.
        for (size, attempts, percent) in [(1, 20, 100.0), (8, 10, 50.0), (60, 2, 100.0)] {
            let count: usize = (0..6)
                .map(|seed| veins(size, attempts, percent, seed).len())
                .sum();
            let expected =
                f64::from(size) * f64::from(attempts) * percent / 100.0 * 79.0 * 60.0 / 256.0;
            #[allow(clippy::cast_precision_loss, reason = "small")]
            let share = count as f64 / 6.0 / expected;
            assert!((0.8..1.1).contains(&share), "{size}: {share}");
        }
        assert_eq!(veins(8, 5, 100.0, 1), veins(8, 5, 100.0, 1));
        assert_ne!(veins(8, 5, 100.0, 1), veins(8, 5, 100.0, 2));
        assert_eq!(veins(8, 5, 0.0, 1), []);
    }

    #[test]
    fn a_vein_is_in_one_piece_across_chunks() {
        let vein = Vein {
            middle: [0.1, 15.9, -0.2],
            direction: [0.6, 0.0, 0.8],
        };
        let mut blocks = Vec::new();
        for size in [1, 2, 5, 17, 64, MAX_ORE_SIZE] {
            let lode = Lode {
                mask: crate::mask::parse("stone", &crate::sim::landscape(1).1).unwrap(),
                pattern: Box::new(Single(states().parse("dirt").unwrap())),
                size,
                attempts: 1,
                percent: 100.0,
                heights: 0..=63,
            };
            vein.blocks(size, lode.radius(), &mut blocks);
            assert_eq!(blocks.len(), size as usize);
            let is_near = |a: BlockPos, b: BlockPos| {
                a != b
                    && a.x
                        .abs_diff(b.x)
                        .max(a.y.abs_diff(b.y))
                        .max(a.z.abs_diff(b.z))
                        == 1
            };
            for &(_, one) in blocks.iter().filter(|_| size > 1) {
                assert!(blocks.iter().any(|&(_, other)| is_near(one, other)));
            }
        }
    }
}
