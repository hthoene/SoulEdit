//! Winding tunnels, rooms and pockets: `//caves`.
//!
//! The middle of a tunnel is a correlated random walk: each step keeps the direction of the last
//! one except for a small random turn (P. M. Kareiva, N. Shigesada, "Analyzing insect movement as
//! a correlated random walk", Oecologia 56, 1983). Along it all blocks nearer than the radius go,
//! which swells and shrinks.

use std::f64::consts::{PI, TAU};
use std::ops::RangeInclusive;
use std::sync::Arc;

use super::ore::share;
use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::state::{Direction, StateId, StateSet};
use crate::world::OldWorld;

/// The most chunks a cave may lead away from the one it starts in. All chunks that near are looked
/// at for each chunk that is computed.
pub const MAX_CAVE_SIZE: u32 = 16;
/// The most caves that may start in a chunk.
pub const MAX_CAVES: u32 = 200;
/// The most rooms or short tunnels of one cave.
pub const MAX_CAVE_PARTS: u32 = 16;

/// The most tunnels that start in a chunk, side branches aside. What would come after them is left
/// out: that bounds the time for a chunk, whatever the numbers are.
const MAX_TUNNELS: u32 = 256;
/// A tunnel goes straight for so many blocks.
const STEP: f64 = 3.0;
/// No tunnel is wider to a side.
const WIDEST: f64 = 4.0;
/// The parts of a cave begin at most so many blocks from its start, along each axis.
const SPREAD: f64 = 12.0;
/// The floor of a cave lies this part of its radius below the middle, which makes it flat.
const FLOOR: f64 = 0.65;

/// Digs caves into a shape. Where they lie depends only on the seed, so each chunk finds the parts
/// of its neighbours' caves by itself.
#[derive(Debug)]
pub struct Caves {
    /// Where.
    pub shape: Arc<dyn Shape>,
    /// How many and how large.
    pub network: CaveNetwork,
    /// What stays.
    pub kept: StateSet,
    /// Water, lava and what holds some. It stays, and so does each block beside, above and below,
    /// so that nothing runs into the caves.
    pub wet: StateSet,
    /// What comes into the caves.
    pub air: StateId,
    /// Decides about places and directions.
    pub random: PositionRandom,
}

/// How many caves there are and what they look like.
#[derive(Clone, Debug, PartialEq)]
pub struct CaveNetwork {
    /// How many chunks a cave can lead away from its start, 1 to [`MAX_CAVE_SIZE`].
    pub size: u32,
    /// The most that start in a chunk, at most [`MAX_CAVES`]. Most chunks with caves have far fewer.
    pub frequency: u32,
    /// Caves start in one of so many chunks, at least 1.
    pub rarity: u32,
    /// The heights all of them keep to.
    pub heights: RangeInclusive<i32>,
    /// The rooms of a system, at most [`MAX_CAVE_PARTS`].
    pub systems: u32,
    /// So many of 100 caves are a system: rooms with several tunnels.
    pub system_percent: f64,
    /// So many of 100 of the others are a pocket: a group of short tunnels.
    pub pocket_percent: f64,
    /// The tunnels of a pocket, at most [`MAX_CAVE_PARTS`].
    pub pocket: RangeInclusive<u32>,
}

/// Random numbers one after another.
struct Throws {
    random: PositionRandom,
    count: i32,
}

impl Throws {
    /// Those of a cave by its number in a chunk.
    fn of(random: PositionRandom, chunk: ChunkPos, number: i32) -> Self {
        Self::new(random.branch(random.at(BlockPos::new(chunk.x, number, chunk.z))))
    }

    const fn new(random: PositionRandom) -> Self {
        Self { random, count: 0 }
    }

    /// Others, independent of these.
    const fn branch(&mut self) -> Self {
        self.count += 1;
        Self::new(self.random.branch(self.count.cast_unsigned() as u64))
    }

    /// From 0 up to but not including 1.
    fn share(&mut self) -> f64 {
        self.count += 1;
        share(self.random.at(BlockPos::new(self.count, 0, 0)))
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + self.share() * (high - low)
    }

    /// A whole number, each of them equally often.
    fn whole(&mut self, range: RangeInclusive<u32>) -> u32 {
        let (low, high) = range.into_inner();
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "between the two"
        )]
        let number = self.between(low.into(), f64::from(high) + 1.0) as u32;
        number
    }
}

/// The block with a coordinate.
#[allow(clippy::cast_possible_truncation, reason = "near a chunk of the world")]
fn floor(at: f64) -> i32 {
    at.floor() as i32
}

/// Everything around a line that is nearer than a radius.
struct Hole {
    from: [f64; 3],
    to: [f64; 3],
    radius: f64,
    /// Its height as a part of its width.
    height: f64,
}

/// The blocks to dig in a chunk.
struct Dug<'a> {
    /// The corners of what can be dug.
    low: [i32; 3],
    high: [i32; 3],
    lowest: i32,
    sets: &'a mut [BlockSet],
}

impl Dug<'_> {
    /// Whether something at most this far from a point can lie in the chunk.
    fn is_near(&self, at: [f64; 3], distance: f64) -> bool {
        [0, 2].into_iter().all(|axis| {
            at[axis] + distance >= f64::from(self.low[axis])
                && at[axis] - distance <= f64::from(self.high[axis]) + 1.0
        })
    }

    fn dig(&mut self, hole: &Hole) {
        let Hole { from, to, .. } = *hole;
        let low: [i32; 3] = std::array::from_fn(|axis| {
            self.low[axis].max(floor(from[axis].min(to[axis]) - hole.radius))
        });
        let high: [i32; 3] = std::array::from_fn(|axis| {
            self.high[axis].min(floor(from[axis].max(to[axis]) + hole.radius))
        });
        let along: [f64; 3] = std::array::from_fn(|axis| to[axis] - from[axis]);
        let length: f64 = along.iter().map(|by| by * by).sum();
        for y in low[1]..=high[1] {
            for z in low[2]..=high[2] {
                for x in low[0]..=high[0] {
                    let at = [x, y, z].map(|at| f64::from(at) + 0.5);
                    let mut away: [f64; 3] = std::array::from_fn(|axis| at[axis] - from[axis]);
                    if length > 0.0 {
                        let passed: f64 = away.iter().zip(along).map(|(a, b)| a * b).sum();
                        let passed = (passed / length).clamp(0.0, 1.0);
                        away = std::array::from_fn(|axis| away[axis] - along[axis] * passed);
                    }
                    away[1] /= hole.height;
                    let square: f64 = away.iter().map(|by| by * by).sum();
                    if square <= hole.radius * hole.radius && away[1] >= -FLOOR * hole.radius {
                        let block = BlockPos::new(x, y, z);
                        let place = usize::try_from(block.section().y - self.lowest).ok();
                        if let Some(set) = place.and_then(|place| self.sets.get_mut(place)) {
                            set.insert(block.index());
                        }
                    }
                }
            }
        }
    }
}

/// A tunnel before it is dug.
struct Tunnel {
    from: [f64; 3],
    /// Its first direction around the compass.
    heading: f64,
    length: f64,
    radius: f64,
    has_branch: bool,
}

impl Tunnel {
    /// Digs what of it lies in the chunk.
    fn dig(self, mut throws: Throws, dug: &mut Dug<'_>) {
        let steps = (self.length / STEP).floor().max(1.0);
        let branch = (self.has_branch && throws.share() < 0.5)
            .then(|| (throws.between(0.3, 0.7) * steps).floor());
        let (mut at, mut heading, mut slope) = (self.from, self.heading, throws.between(-0.4, 0.4));
        let (mut turn, mut tilt) = (0.0, 0.0);
        let mut step = 0.0;
        while step < steps {
            // Nothing of the rest, side branches included, is further away than this.
            let left = (steps - step) * STEP;
            if !dug.is_near(at, left + WIDEST) {
                return;
            }
            turn = turn * 0.7 + throws.between(-0.3, 0.3);
            heading += turn;
            tilt = tilt * 0.7 + throws.between(-0.12, 0.12);
            slope = (slope * 0.9 + tilt).clamp(-0.9, 0.9);
            let (sin, cos) = heading.sin_cos();
            let (up, flat) = slope.sin_cos();
            let by = [cos * flat, up, sin * flat].map(|part| part * STEP);
            let to = std::array::from_fn(|axis| at[axis] + by[axis]);
            // Narrow at both ends.
            let swell = 0.55 + 0.45 * ((step + 0.5) / steps * PI).sin().sqrt();
            let radius = self.radius * swell * throws.between(0.8, 1.2);
            dug.dig(&Hole {
                from: at,
                to,
                radius: radius.clamp(1.0, WIDEST),
                height: 1.0,
            });
            if branch == Some(step) {
                let side = if throws.share() < 0.5 { -1.0 } else { 1.0 };
                let branch = Self {
                    from: at,
                    heading: heading + side * throws.between(0.8, 1.6),
                    length: left * throws.between(0.4, 1.0),
                    radius: self.radius * 0.8,
                    has_branch: false,
                };
                branch.dig(throws.branch(), dug);
            }
            at = to;
            step += 1.0;
        }
    }
}

impl CaveNetwork {
    /// How far something of a cave can lie from its start along x and z.
    fn reach(&self) -> f64 {
        f64::from(self.size.clamp(1, MAX_CAVE_SIZE)) * 16.0
    }

    /// Digs what the caves that start in a chunk leave in the one of `dug`.
    fn dig(&self, start: ChunkPos, random: PositionRandom, dug: &mut Dug<'_>) {
        let mut throws = Throws::of(random, start, 0);
        if throws.share() * f64::from(self.rarity) >= 1.0 {
            return;
        }
        // Few are more frequent than many: a fifth of the most on average.
        let most = f64::from(self.frequency.min(MAX_CAVES)) + 1.0;
        let caves = floor(most * throws.share().powi(4));
        let corner = start.section(0).bounds().min();
        let (lowest, highest) = (
            f64::from(*self.heights.start()),
            f64::from(*self.heights.end()),
        );
        let spread = SPREAD.min(self.reach() / 4.0);
        let longest = self.reach() - spread - WIDEST;
        let mut tunnels = 0;
        for number in 1..=caves {
            if tunnels >= MAX_TUNNELS {
                return;
            }
            let mut throws = Throws::of(random, start, number);
            let from = [
                f64::from(corner.x) + throws.share() * 16.0,
                // More of them deep down than high up.
                lowest + throws.share().powi(2) * (highest - lowest + 1.0),
                f64::from(corner.z) + throws.share() * 16.0,
            ];
            let near = |throws: &mut Throws| {
                let [x, y, z] = from;
                let beside = [(); 3].map(|()| throws.between(-spread, spread));
                [x + beside[0], y + beside[1] / 2.0, z + beside[2]]
            };
            let heading = throws.share() * TAU;
            let tunnel = |throws: &mut Throws, from, heading, length| Tunnel {
                from,
                heading,
                length,
                // Most are narrow.
                radius: 1.7 + throws.share().powi(2) * 1.6,
                has_branch: true,
            };
            let is_system = throws.share() * 100.0 < self.system_percent && self.systems > 0;
            if is_system {
                for _ in 0..self.systems.min(MAX_CAVE_PARTS) {
                    let middle = near(&mut throws);
                    dug.dig(&Hole {
                        from: middle,
                        to: middle,
                        radius: throws.between(4.0, 7.5).min(self.reach() / 4.0),
                        height: throws.between(0.45, 0.75),
                    });
                    let count = throws.whole(2..=4);
                    let first = throws.share() * TAU;
                    for number in 0..count {
                        let part = f64::from(number) + throws.between(-0.25, 0.25);
                        let heading = first + part / f64::from(count) * TAU;
                        let length = longest * throws.between(0.3, 0.9);
                        let tunnel = tunnel(&mut throws, middle, heading, length);
                        tunnel.dig(throws.branch(), dug);
                    }
                    tunnels += count;
                }
            } else if throws.share() * 100.0 < self.pocket_percent {
                let (least, most) = (*self.pocket.start(), *self.pocket.end());
                let count = throws.whole(least.min(most)..=most).min(MAX_CAVE_PARTS);
                for _ in 0..count {
                    let from = near(&mut throws);
                    let heading = throws.share() * TAU;
                    let length = throws.between(8.0, 20.0).min(longest);
                    let tunnel = tunnel(&mut throws, from, heading, length);
                    tunnel.dig(throws.branch(), dug);
                }
                tunnels += count;
            } else {
                let length = longest * throws.between(0.35, 1.0);
                let tunnel = tunnel(&mut throws, from, heading, length);
                tunnel.dig(throws.branch(), dug);
                tunnels += 1;
            }
        }
    }
}

impl Caves {
    /// Leaves out what may not go.
    fn spare(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        let Some(here) = old.section(at) else {
            *set = BlockSet::EMPTY;
            return;
        };
        set.subtract(&here.blocks.matching(&self.kept));
        let wet = here.blocks.matching(&self.wet);
        set.subtract(&wet);
        for side in Direction::ALL {
            set.subtract(&wet.stepped(side));
            if let Some(beyond) = old.section(at.offset(side.offset())) {
                let wet = beyond.blocks.matching(&self.wet);
                set.subtract(&wet.leaving(side.opposite()));
            }
        }
    }
}

impl ColumnOperation for Caves {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let chunks = self.shape.chunks()?;
        super::is_sparse(&self.shape.bounds(), chunks.len()).then_some(chunks)
    }

    fn reach(&self) -> Reach {
        Reach::blocks(1)
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let (Some(first), Some(last)) = (new.first(), new.last()) else {
            return;
        };
        let lowest = first.y;
        let (low, high) = (
            at.section(lowest).bounds().min(),
            at.section(last.y).bounds().max(),
        );
        let heights = &self.network.heights;
        let mut sets = vec![BlockSet::EMPTY; new.len()];
        let mut dug = Dug {
            low: [low.x, low.y.max(*heights.start()), low.z],
            high: [high.x, high.y.min(*heights.end()), high.z],
            lowest,
            sets: &mut sets,
        };
        let around = self.network.size.clamp(1, MAX_CAVE_SIZE).cast_signed();
        for (dx, dz) in (-around..=around).flat_map(|x| (-around..=around).map(move |z| (x, z))) {
            let start = ChunkPos::new(at.x.saturating_add(dx), at.z.saturating_add(dz));
            self.network.dig(start, self.random, &mut dug);
        }
        for (section, set) in new.iter_mut().zip(&mut sets) {
            let at = at.section(section.y);
            if set.is_empty() {
                continue;
            }
            set.intersect(&self.shape.blocks_in(at));
            self.spare(at, old, set);
            if !set.is_empty() {
                section.blocks.fill_set(set, self.air);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::common::pos::BlockIndex;
    use crate::common::state::Fact;
    use crate::sim::{SimClock, SimWorld, states};

    fn network() -> CaveNetwork {
        CaveNetwork {
            size: 3,
            frequency: 12,
            rarity: 2,
            heights: 4..=60,
            systems: 2,
            system_percent: 30.0,
            pocket_percent: 30.0,
            pocket: 1..=4,
        }
    }

    fn caves(area: BlockBox, network: CaveNetwork, seed: u64) -> Caves {
        let table = states();
        Caves {
            shape: Arc::new(area),
            network,
            kept: [table.parse("spawner").unwrap(), table.parse("air").unwrap()]
                .into_iter()
                .collect(),
            wet: table.with_fact(Fact::Liquid).clone(),
            air: table.parse("air").unwrap(),
            random: PositionRandom::new(seed),
        }
    }

    fn area(min: [i32; 3], max: [i32; 3]) -> BlockBox {
        let [min, max] = [min, max].map(|[x, y, z]| BlockPos::new(x, y, z));
        BlockBox::new(min, max)
    }

    fn world(block: &str) -> SimWorld {
        SimWorld::new(0..=5, states().parse(block).unwrap(), SimClock::default())
    }

    /// The blocks that become air in some chunks.
    fn dug(
        caves: &Caves,
        world: &SimWorld,
        chunks: impl IntoIterator<Item = ChunkPos>,
    ) -> HashSet<BlockPos> {
        let mut found = HashSet::new();
        for chunk in chunks {
            let heights = caves.bounds().section_heights();
            let mut new: Vec<_> = heights.map(SectionContent::keep).collect();
            caves.compute(chunk, world, &mut new);
            for section in &new {
                let at = chunk.section(section.y);
                let blocks = BlockIndex::all();
                let gone = blocks.filter(|&block| section.blocks.get(block) == caves.air);
                found.extend(gone.map(|block| at.block(block)));
            }
        }
        found
    }

    #[test]
    fn caves_stay_in_the_selection_and_do_not_depend_on_the_order() {
        let stone = world("stone");
        let small = area([-37, 9, -20], [41, 50, 39]);
        for seed in 0..4 {
            let whole = caves(area([-64, 0, -64], [79, 95, 79]), network(), seed);
            let all = dug(&whole, &stone, whole.bounds().chunks());
            assert!(all.len() > 2_000, "{seed}: {}", all.len());
            assert!(all.iter().all(|at| (4..=60).contains(&at.y)));
            let mut chunks: Vec<_> = whole.bounds().chunks().collect();
            chunks.reverse();
            assert_eq!(all, dug(&whole, &stone, chunks));
            // The same caves, cut off at its sides.
            let part = caves(small, network(), seed);
            let found = dug(&part, &stone, part.bounds().chunks());
            assert_eq!(
                found,
                all.into_iter().filter(|&at| small.contains(at)).collect()
            );
        }
    }

    #[test]
    fn no_cave_leads_further_than_its_size() {
        for (size, seed) in [(1, 1), (1, 2), (2, 3), (3, 4)] {
            let network = CaveNetwork {
                size,
                frequency: MAX_CAVES,
                rarity: 1,
                ..network()
            };
            // Everything that starts in one chunk, dug into chunks far beyond.
            let far = 16 * (size.cast_signed() + 2);
            let mut found = 0;
            for chunk in area([-far, 0, -far], [far, 0, far]).chunks() {
                let mut sets = vec![BlockSet::EMPTY; 4];
                let corner = chunk.section(0).bounds().min();
                let mut dug = Dug {
                    low: [corner.x, 0, corner.z],
                    high: [corner.x + 15, 63, corner.z + 15],
                    lowest: 0,
                    sets: &mut sets,
                };
                network.dig(ChunkPos::new(0, 0), PositionRandom::new(seed), &mut dug);
                let count: u32 = sets.iter().map(BlockSet::count).sum();
                let away = chunk.x.unsigned_abs().max(chunk.z.unsigned_abs());
                assert!(count == 0 || away <= size, "{size}: {chunk:?}");
                found += count;
            }
            assert!(found > 100, "{size}: {found}");
        }
    }

    #[test]
    fn nothing_beside_water_and_nothing_kept_is_dug() {
        let table = states();
        let [water, lava, spawner] =
            ["water", "lava", "spawner"].map(|name| table.parse(name).unwrap());
        let mut world = world("stone");
        let area = area([0, 0, 0], [47, 63, 47]);
        let mut wet = HashSet::new();
        for (x, z) in (0..48).flat_map(|x| (0..48).map(move |z| (x, z))) {
            // Layers at the borders of sections, pools, and spots of what stays.
            for (y, state) in [(15, water), (32, lava), (47, spawner)] {
                if (x / 5 + z / 7) % 2 == 0 {
                    let at = BlockPos::new(x, y, z);
                    world.set_state(at, state);
                    wet.extend((state != spawner).then_some(at));
                }
            }
        }
        let network = CaveNetwork {
            frequency: 100,
            rarity: 1,
            ..network()
        };
        let caves = caves(area, network, 5);
        let found = dug(&caves, &world, area.chunks());
        let stone = table.parse("stone").unwrap();
        for &at in &found {
            assert_eq!(world.state(at), Some(stone));
            for side in Direction::ALL {
                assert!(!wet.contains(&at.offset(side.offset())), "{at:?}");
            }
        }
        assert!(found.iter().any(|at| at.y == 15) && found.iter().any(|at| at.y == 47));
    }
}
