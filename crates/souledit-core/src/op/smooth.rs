//! Smoothing terrain by height.

use std::sync::Arc;

use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, ChunkPos, SectionPos};
use crate::common::section::{BlockEntity, BlockSet, SectionContent};
use crate::common::shared::{Failure, Shared};
use crate::common::state::{Fact, StateId, StateSet, StateTable};
use crate::mask::{Mask, MaskPlan};
use crate::world::OldWorld;

/// The weights of a normal distribution with the deviation 1 at the distances 0 to 2; the
/// two-dimensional one is their product.
const WEIGHTS: [f32; 3] = [0.402_62, 0.244_201_34, 0.054_488_685];
/// So many blocks of a column move along with its surface.
const LAYER: i32 = 4;
/// The heights of a pass depend on those so far away.
const KERNEL_REACH: i32 = 2;

/// Averages the heights of the ground in a box and moves the surface there.
#[derive(Debug)]
pub struct Smooth {
    area: BlockBox,
    iterations: u32,
    ground: Box<dyn Mask>,
    states: Kinds,
    shared: Arc<Shared>,
}

/// What a state is to the surface.
#[derive(Debug)]
struct Kinds {
    air: StateId,
    /// Air and fluids.
    open: StateSet,
    solid: StateSet,
    with_data: StateSet,
}

/// The height of each column of a chunk, by the places of a layer.
type Surface = [i32; 256];

/// The heights of the columns of a rectangle.
struct Heights {
    min: [i32; 2],
    size: [usize; 2],
    /// Row by row along x.
    values: Vec<f32>,
}

/// The ground of a chunk and its old blocks.
struct Terrain<'a> {
    old: &'a dyn OldWorld,
    /// The height of the lowest entry of `ground`.
    first: i32,
    /// Which blocks are ground, for each section of the box.
    ground: Vec<BlockSet>,
}

/// The mask of `//smooth` when none is given: solid blocks, but no trees.
pub fn natural_ground(table: &StateTable) -> MaskPlan {
    let mut ground = table.with_fact(Fact::Solid).clone();
    for tag in ["minecraft:logs", "minecraft:leaves"] {
        for &block in table.tag(tag).unwrap_or_default() {
            let states = table.block(block).states();
            ground.subtract(&states.filter_map(|number| table.state(number)).collect());
        }
    }
    MaskPlan::states(ground)
}

impl Smooth {
    /// Smooths the ground, which is what matches `ground`, as many times as given. The table and
    /// the rest come from the context the mask was read with.
    pub fn new(
        area: BlockBox,
        iterations: u32,
        ground: Box<dyn Mask>,
        (table, shared): (&StateTable, Arc<Shared>),
    ) -> Self {
        let air = table.find("minecraft:air");
        let mut open = table.with_fact(Fact::Air).clone();
        open.unite(table.with_fact(Fact::Liquid));
        Self {
            area,
            iterations,
            ground,
            shared,
            states: Kinds {
                air: air.map_or(StateId::KEEP, |air| table.block(air).default_state()),
                open,
                solid: table.with_fact(Fact::Solid).clone(),
                with_data: table.with_fact(Fact::BlockEntity).clone(),
            },
        }
    }

    /// How far away the heights lie that decide about a column.
    fn margin(&self) -> i32 {
        i32::try_from(self.iterations)
            .unwrap_or(i32::MAX)
            .saturating_mul(KERNEL_REACH)
    }

    /// The part of the box in a chunk.
    fn part(&self, chunk: ChunkPos) -> Option<BlockBox> {
        let (min, max) = (self.area.min(), self.area.max());
        let column = BlockBox::new(
            SectionPos::new(chunk.x, min.y >> 4, chunk.z).bounds().min(),
            SectionPos::new(chunk.x, max.y >> 4, chunk.z).bounds().max(),
        );
        self.area.intersection(&column)
    }

    /// The height of the ground in the columns of a chunk that lie in `part`, by the places of a
    /// layer; the bottom of the box where there is none. `None` if the chunk is not loaded.
    fn surface(&self, chunk: ChunkPos, part: &BlockBox, old: &dyn OldWorld) -> Option<Surface> {
        let mut surface = [self.area.min().y; 256];
        // The columns of which nothing is found yet, as rows along x.
        let mut open = [u16::MAX; 16];
        for y in self.area.section_heights().rev() {
            let at = chunk.section(y);
            old.section(at)?;
            let mut found = BlockSet::from_box(at, part);
            let rows = || BlockIndex::all().step_by(16).zip((0..16).cycle());
            for (row, z) in rows() {
                found.set_row(row, found.row(row) & open[z]);
            }
            if found.is_empty() {
                break;
            }
            self.ground.retain(at, old, &mut found);
            // From the bottom up, so the highest one of a column stays.
            for block in found.iter() {
                surface[block.get() & 255] = at.block(block).y;
            }
            for (row, z) in rows() {
                open[z] &= !found.row(row);
            }
        }
        Some(surface)
    }

    /// The heights around a chunk as far as they matter for it, and those of the chunk itself.
    fn heights(&self, chunk: ChunkPos, old: &dyn OldWorld) -> Option<(Heights, Surface)> {
        let part = self.part(chunk)?;
        let by = self.margin().unsigned_abs();
        let around = part.grown(by).intersection(&self.area)?;
        let own = self.surface(chunk, &part, old)?;
        let [width, _, depth] = around.size().map(|n| n as usize);
        let mut heights = Heights {
            min: [around.min().x, around.min().z],
            size: [width, depth],
            values: vec![0.0; width * depth],
        };
        for neighbor in around.chunks() {
            let Some(columns) = self.part(neighbor).and_then(|p| p.intersection(&around)) else {
                continue;
            };
            let surface = if neighbor == chunk {
                Some(own)
            } else {
                self.surface(neighbor, &columns, old)
            };
            for z in columns.min().z..=columns.max().z {
                for x in columns.min().x..=columns.max().x {
                    let height = if let Some(surface) = &surface {
                        surface[BlockIndex::at(x, 0, z).get()]
                    } else {
                        // Nothing is known of a chunk that is not loaded: as if the ground went
                        // on level.
                        let x = x.clamp(part.min().x, part.max().x);
                        let z = z.clamp(part.min().z, part.max().z);
                        own[BlockIndex::at(x, 0, z).get()]
                    };
                    heights.set(x, z, height);
                }
            }
        }
        Some((heights, own))
    }
}

impl Heights {
    fn place(&self, x: i32, z: i32) -> usize {
        let [x, z] = [x.abs_diff(self.min[0]), z.abs_diff(self.min[1])].map(|n| n as usize);
        z * self.size[0] + x
    }

    #[allow(clippy::cast_precision_loss, reason = "heights are below 2^23")]
    fn set(&mut self, x: i32, z: i32, height: i32) {
        let place = self.place(x, z);
        self.values[place] = height as f32;
    }

    /// The height as a whole number, halves upwards.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "between heights of a world"
    )]
    fn get(&self, x: i32, z: i32) -> i32 {
        (self.values[self.place(x, z)] + 0.5).floor() as i32
    }

    /// One pass over all columns. Where the rectangle ends, its last column counts again; inside
    /// of the box that is wrong, but reaches no further than the margin.
    fn smooth(&mut self, buffer: &mut Vec<f32>) {
        let [width, depth] = self.size;
        for (step, count) in [(1, width), (width, depth)] {
            buffer.clear();
            buffer.extend((0..self.values.len()).map(|place| {
                let along = place / step % count;
                let first = place - along * step;
                let value = |at: usize| self.values[first + at.min(count - 1) * step];
                WEIGHTS[0] * value(along)
                    + WEIGHTS[1] * (value(along.saturating_sub(1)) + value(along + 1))
                    + WEIGHTS[2] * (value(along.saturating_sub(2)) + value(along + 2))
            }));
            std::mem::swap(&mut self.values, buffer);
        }
    }
}

impl Terrain<'_> {
    fn is_ground(&self, at: BlockPos) -> bool {
        let section = usize::try_from((at.y >> 4) - self.first).ok();
        section
            .and_then(|section| self.ground.get(section))
            .is_some_and(|ground| ground.contains(at.index()))
    }

    fn data(&self, at: BlockPos) -> Option<&BlockEntity> {
        let section = self.old.section(at.section())?;
        let mut entities = section.block_entities.iter();
        entities.find(|entity| entity.block == at.index())
    }

    /// Puts what stood at the height `from` at the height `to` of a column.
    fn move_block(&self, column: BlockPos, from: i32, to: i32, new: &mut [SectionContent]) {
        let from = BlockPos { y: from, ..column };
        let Some(state) = self.old.state(from) else {
            return;
        };
        self.put(BlockPos { y: to, ..column }, state, new);
        if let Some(entity) = self.data(from)
            && let Some(section) = self.section(to, new)
        {
            section.block_entities.push(BlockEntity {
                block: BlockPos { y: to, ..column }.index(),
                data: entity.data.clone(),
            });
        }
    }

    fn put(&self, at: BlockPos, state: StateId, new: &mut [SectionContent]) {
        if let Some(section) = self.section(at.y, new) {
            section.blocks.set(at.index(), state);
        }
    }

    fn section<'n>(&self, y: i32, new: &'n mut [SectionContent]) -> Option<&'n mut SectionContent> {
        new.get_mut(usize::try_from((y >> 4) - self.first).ok()?)
    }
}

impl Smooth {
    /// Brings the surface of a column from its height, that of `top`, to another one.
    fn reshape(&self, top: BlockPos, target: i32, land: &Terrain<'_>, new: &mut [SectionContent]) {
        let (low, high) = (self.area.min().y, self.area.max().y);
        let at = |y| BlockPos { y, ..top };
        let state = |y| land.old.state(at(y));
        let is = |y, states: &StateSet| state(y).is_some_and(|state| states.contains(state));

        let layer = (1..LAYER)
            .take_while(|down| top.y - down >= low && land.is_ground(at(top.y - down)))
            .count();
        let bottom = top.y - i32::try_from(layer).unwrap_or(0);
        let by = target - top.y;
        // Data cannot be in two places, so containers never fill a gap.
        let under = (bottom - 1..=top.y)
            .filter(|&y| y >= low && land.is_ground(at(y)) && !is(y, &self.states.with_data))
            .find_map(state);
        let Some(under) = under else {
            return;
        };
        let plants = (top.y + 1..=high)
            .take_while(|&y| {
                let other = state(y).is_some_and(|state| {
                    !self.states.open.contains(state) && !self.states.solid.contains(state)
                });
                other && !land.is_ground(at(y))
            })
            .count();
        let plants = i32::try_from(plants).unwrap_or(0);
        let above = state(top.y + plants + 1)
            .filter(|&state| self.states.open.contains(state))
            .unwrap_or(self.states.air);

        for y in bottom..bottom + by {
            land.put(at(y), under, new);
        }
        for y in bottom.max(low - by)..=top.y {
            land.move_block(top, y, y + by, new);
        }
        for y in top.y + 1..=top.y + plants {
            let to = y + by;
            // They make no room for themselves; where something is in the way, they are gone.
            let is_free = to <= top.y + plants || is(to, &self.states.open);
            if to <= high && is_free {
                land.move_block(top, y, to, new);
            }
        }
        for y in target + plants + 1..=top.y + plants {
            land.put(at(y), above, new);
        }
    }
}

impl ColumnOperation for Smooth {
    fn bounds(&self) -> BlockBox {
        self.area
    }

    fn reach(&self) -> Reach {
        let mask = self.ground.reach();
        let margin = self.margin().unsigned_abs();
        if margin <= 16 {
            // One more for the blocks below and above the box.
            return mask.moved(margin).and(Reach::blocks(1));
        }
        let area = self.area.grown(mask.blocks.max(1));
        mask.and(Reach::area(area))
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, chunk: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let (Some(part), Some((mut heights, surface))) =
            (self.part(chunk), self.heights(chunk, old))
        else {
            return;
        };
        let mut buffer = Vec::with_capacity(heights.values.len());
        for _ in 0..self.iterations {
            heights.smooth(&mut buffer);
        }
        let sections = new.iter().map(|section| {
            let at = chunk.section(section.y);
            let mut ground = BlockSet::from_box(at, &part);
            self.ground.retain(at, old, &mut ground);
            ground
        });
        let land = Terrain {
            old,
            first: self.area.min().y >> 4,
            ground: sections.collect(),
        };
        for z in part.min().z..=part.max().z {
            for x in part.min().x..=part.max().x {
                let top = BlockPos::new(x, surface[BlockIndex::at(x, 0, z).get()], z);
                let target = heights.get(x, z);
                if target != top.y && land.is_ground(top) {
                    self.reshape(top, target, &land, new);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::nbt::{Compound, EncodedCompound};
    use crate::common::shape::Shape;
    use crate::common::testing::Rng;
    use crate::sim::{SimClock, SimWorld, states};
    use crate::world::WorldAccess;

    fn area(a: [i32; 3], b: [i32; 3]) -> BlockBox {
        let [a, b] = [a, b].map(|[x, y, z]| BlockPos::new(x, y, z));
        BlockBox::new(a, b)
    }

    struct Land {
        table: Arc<StateTable>,
        world: SimWorld,
    }

    impl Land {
        /// Stone up to a height for each column, with dirt and grass on top.
        fn new(height: impl Fn(i32, i32) -> i32) -> Self {
            let table = Arc::new(states());
            let state = |name: &str| table.parse(name).unwrap();
            let mut world = SimWorld::new(0..=3, state("air"), SimClock::default());
            for (x, z) in (-24..40).flat_map(|x| (-24..40).map(move |z| (x, z))) {
                let top = height(x, z);
                for y in 0..=top {
                    let name = match top - y {
                        0 => "grass_block",
                        1..=2 => "dirt",
                        _ => "stone",
                    };
                    world.set_state(BlockPos::new(x, y, z), state(name));
                }
            }
            Self { table, world }
        }

        fn set(&mut self, at: [i32; 3], name: &str) {
            let [x, y, z] = at;
            let state = self.table.parse(name).unwrap();
            self.world.set_state(BlockPos::new(x, y, z), state);
        }

        fn smooth(&mut self, area: BlockBox, iterations: u32) {
            let ground = natural_ground(&self.table).into_mask(&self.table);
            let smooth = Smooth::new(area, iterations, ground, (&self.table, Arc::default()));
            let old = self.world.clone();
            for chunk in area.chunks() {
                let heights = area.section_heights();
                let mut new: Vec<_> = heights.map(SectionContent::keep).collect();
                smooth.compute(chunk, &old, &mut new);
                self.world.write(chunk, &new).unwrap();
            }
        }

        fn column(&self, x: i32, z: i32, heights: std::ops::RangeInclusive<i32>) -> Vec<String> {
            let state = |y| self.world.state(BlockPos::new(x, y, z)).unwrap();
            let name = |y| self.table.text(state(y)).to_string();
            heights
                .map(|y| name(y).trim_start_matches("minecraft:").to_owned())
                .collect()
        }

        fn height(&self, x: i32, z: i32) -> i32 {
            let ground = self.table.with_fact(Fact::Solid);
            let is_ground = |&y: &i32| {
                let state = self.world.state(BlockPos::new(x, y, z)).unwrap();
                ground.contains(state)
            };
            (0..64).rev().find(is_ground).unwrap_or(-1)
        }
    }

    #[test]
    fn heights_are_those_of_a_slow_version() {
        for (seed, iterations) in [(1, 1), (2, 3), (3, 8), (4, 9), (5, 20)] {
            let mut rng = Rng::new(seed);
            let rough: Vec<i32> = (0..64 * 64)
                .map(|_| 20 + i32::try_from(rng.below(12)).unwrap())
                .collect();
            let old = |x: i32, z: i32| rough[usize::try_from((x + 24) * 64 + z + 24).unwrap()];
            let mut land = Land::new(old);
            let area = area([-9, 10, 3], [21, 45, 30]);
            let (min, max) = (area.min(), area.max());
            land.smooth(area, iterations);

            let mut heights = std::collections::HashMap::new();
            for (x, z) in (min.x..=max.x).flat_map(|x| (min.z..=max.z).map(move |z| (x, z))) {
                heights.insert((x, z), f64::from(old(x, z)));
            }
            let weight = |d: i32| (-f64::from(d * d) / 2.0).exp();
            let total: f64 = (-2..=2).map(weight).sum();
            for _ in 0..iterations {
                let before = heights.clone();
                for (&(x, z), height) in &mut heights {
                    *height = (-2..=2)
                        .flat_map(|dx| (-2..=2).map(move |dz| (dx, dz)))
                        .map(|(dx, dz)| {
                            let x = (x + dx).clamp(min.x, max.x);
                            let z = (z + dz).clamp(min.z, max.z);
                            before[&(x, z)] * weight(dx) * weight(dz) / total / total
                        })
                        .sum();
                }
            }
            for x in -24..40 {
                for z in -24..40 {
                    let found = f64::from(land.height(x, z));
                    let wanted = heights.get(&(x, z));
                    match wanted {
                        Some(wanted) => assert!(
                            (found - wanted).abs() < 0.501,
                            "seed {seed}, {x} {z}: {found} instead of {wanted}"
                        ),
                        None => assert_eq!(land.height(x, z), old(x, z), "{x} {z}"),
                    }
                }
            }
        }
    }

    #[test]
    fn the_surface_moves_with_what_grows_on_it() {
        // A hole of one column and a peak of one column in level ground.
        let (hole, peak) = ((4, 4), (12, 4));
        let mut land = Land::new(|x, z| match (x, z) {
            _ if (x, z) == hole => 14,
            _ if (x, z) == peak => 30,
            _ => 20,
        });
        land.set([hole.0, 15, hole.1], "oak_sign");
        land.set([peak.0, 31, peak.1], "oak_sign");
        land.set([peak.0, 32, peak.1], "water[level=0]");
        land.smooth(area([-8, 8, -8], [24, 40, 24]), 1);
        let sign = "oak_sign[rotation=0]";
        let grass = "grass_block[snowy=false]";
        assert_eq!(
            land.column(hole.0, hole.1, 13..=21),
            [
                "stone", "stone", "stone", "stone", "dirt", "dirt", grass, sign, "air"
            ]
        );
        let peak = land.column(peak.0, peak.1, 19..=33);
        assert_eq!(
            peak[..6],
            ["stone", "dirt", "dirt", grass, sign, "water[level=0]"]
        );
        assert!(peak[5..14].iter().all(|state| state == "water[level=0]"));
        assert_eq!(peak[14], "air");
    }

    #[test]
    fn data_moves_along_and_is_never_doubled() {
        let mut land = Land::new(|x, z| if (x, z) == (4, 4) { 14 } else { 20 });
        let data = EncodedCompound::new(&Compound::new()).unwrap();
        for y in 12..=14 {
            land.set([4, y, 4], "chest[facing=north,type=single]");
            let at = BlockPos::new(4, y, 4);
            let block = at.index();
            let data = data.clone();
            land.world.set_block_entity(at, BlockEntity { block, data });
        }
        land.smooth(area([-8, 8, -8], [24, 40, 24]), 1);
        let chests: usize = (0..4)
            .map(|y| {
                let section = land.world.section(SectionPos::new(0, y, 0)).unwrap();
                section.block_entities.len()
            })
            .sum();
        assert_eq!((land.height(4, 4), chests), (19, 3));
    }

    #[test]
    fn columns_without_ground_stay_and_nothing_leaves_the_box() {
        let mut land = Land::new(|x, _| if x < 8 { 30 } else { 5 });
        let area = area([0, 20, 0], [15, 26, 15]);
        assert_eq!(area.bounds(), area);
        let before = land.world.clone();
        land.smooth(area, 4);
        for x in -24..40 {
            for y in 0..64 {
                let at = BlockPos::new(x, y, 7);
                if !area.contains(at) || x >= 8 {
                    assert_eq!(land.world.state(at), before.state(at), "{at:?}");
                }
            }
        }
        assert!(land.height(7, 7) == 30 && land.column(7, 7, 26..=26) == ["air"]);
    }
}
