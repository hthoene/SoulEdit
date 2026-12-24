//! Smoothing terrain by height, with or without layers of snow on it.

use std::fmt;
use std::sync::Arc;

use super::moving::copy_block;
use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shared::{Failure, Shared};
use crate::common::state::{Direction, Fact, StateId, StateSet, StateTable};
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
    snow: Option<Snow>,
    goal: Option<Goal>,
    shared: Arc<Shared>,
}

/// Tells where the ground of a column shall go: from x, z and the height that smoothing gives it,
/// in blocks. Columns without an answer stay as they are.
struct Goal(Box<dyn Fn(i32, i32, f32) -> Option<f32> + Send + Sync>);

impl fmt::Debug for Goal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Goal")
    }
}

/// Snow on the ground, which shows heights between two blocks.
#[derive(Debug)]
struct Snow {
    /// The states with 1 to 8 layers.
    layers: Vec<StateId>,
    block: StateId,
    /// So many blocks below the layers become snow as well.
    below: i32,
}

/// So many layers of snow are as high as a block.
const LAYERS: f32 = 8.0;

/// What a state is to the surface.
#[derive(Debug)]
struct Kinds {
    air: StateId,
    /// Air and fluids.
    open: StateSet,
    liquid: StateSet,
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
    MaskPlan::states(ground_states(table))
}

/// The mask of `//snowsmooth` when none is given: as [`natural_ground`], and the snow on it.
pub fn snowy_ground(table: &StateTable) -> MaskPlan {
    let mut firm = ground_states(table);
    let layers = table.find("minecraft:snow").map(|snow| table.block(snow));
    let layers = layers.into_iter().flat_map(|snow| {
        let states = snow.states();
        states.filter_map(|number| table.state(number))
    });
    let layers: StateSet = layers.collect();
    firm.subtract(&layers);
    // Snow on trees is no ground.
    let on_ground = MaskPlan::states(firm.clone()).neighbors(&[Direction::Down], 1..=1, table);
    let snow = MaskPlan::all(vec![MaskPlan::states(layers), on_ground], table);
    MaskPlan::any(vec![MaskPlan::states(firm), snow], table)
}

fn ground_states(table: &StateTable) -> StateSet {
    let mut ground = table.with_fact(Fact::Solid).clone();
    for tag in ["minecraft:logs", "minecraft:leaves"] {
        for &block in table.tag(tag).unwrap_or_default() {
            let states = table.block(block).states();
            ground.subtract(&states.filter_map(|number| table.state(number)).collect());
        }
    }
    ground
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
            snow: None,
            goal: None,
            states: Kinds {
                air: air.map_or(StateId::KEEP, |air| table.block(air).default_state()),
                open,
                liquid: table.with_fact(Fact::Liquid).clone(),
                solid: table.with_fact(Fact::Solid).clone(),
                with_data: table.with_fact(Fact::BlockEntity).clone(),
            },
        }
    }

    /// Shows the fraction of the heights with layers of snow and puts so many blocks of snow below
    /// them. `None` if there is no snow.
    pub fn with_snow(self, below: u32, table: &StateTable) -> Option<Self> {
        let layer = table.block(table.find("minecraft:snow")?);
        let count = layer.property("layers")?;
        let first = layer.default_state();
        let layers = (1..=8).map(|n: u8| layer.with(first, count, &n.to_string()));
        let snow = Snow {
            layers: layers.collect::<Option<_>>()?,
            block: table
                .block(table.find("minecraft:snow_block")?)
                .default_state(),
            below: i32::try_from(below).unwrap_or(i32::MAX),
        };
        Some(Self {
            snow: Some(snow),
            ..self
        })
    }

    /// Moves the ground to other heights than those that smoothing gives it. `goal` gets x, z and
    /// that height, in blocks, and answers the new one or `None` to leave the column alone.
    #[must_use]
    pub fn towards(
        self,
        goal: impl Fn(i32, i32, f32) -> Option<f32> + Send + Sync + 'static,
    ) -> Self {
        Self {
            goal: Some(Goal(Box::new(goal))),
            ..self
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

    /// The height of a column whose highest block of ground is `top`: that of the block, or with
    /// layers of snow that of the block below them and the fraction they show.
    #[allow(clippy::cast_precision_loss, reason = "heights are below 2^20")]
    fn level(&self, top: BlockPos, old: &dyn OldWorld) -> f32 {
        let layer = self.snow.as_ref().and_then(|snow| {
            let state = old.state(top)?;
            snow.layers.iter().position(|&layer| layer == state)
        });
        match layer {
            Some(layer) => (top.y - 1) as f32 + layer as f32 / LAYERS,
            None => top.y as f32,
        }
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
                    let top = |x, z, surface: &Surface| {
                        BlockPos::new(x, surface[BlockIndex::at(x, 0, z).get()], z)
                    };
                    let top = if let Some(surface) = &surface {
                        top(x, z, surface)
                    } else {
                        // Nothing is known of a chunk that is not loaded: as if the ground went
                        // on level.
                        let x = x.clamp(part.min().x, part.max().x);
                        let z = z.clamp(part.min().z, part.max().z);
                        top(x, z, &own)
                    };
                    heights.set(x, z, self.level(top, old));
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

    /// The height in blocks.
    fn at(&self, x: i32, z: i32) -> f32 {
        self.values[self.place(x, z)]
    }

    fn set(&mut self, x: i32, z: i32, height: f32) {
        let place = self.place(x, z);
        self.values[place] = height;
    }

    /// The height in parts of a block, as a whole number, halves upwards.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "between heights of a world"
    )]
    fn get(&self, x: i32, z: i32, parts: f32) -> i32 {
        (self.values[self.place(x, z)] * parts + 0.5).floor() as i32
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

    /// Puts what stood at the height `from` at the height `to` of a column.
    fn move_block(&self, column: BlockPos, from: i32, to: i32, new: &mut [SectionContent]) {
        let from = BlockPos { y: from, ..column };
        if let Some(old) = self.old.section(from.section())
            && let Some(section) = self.section(to, new)
        {
            let to = BlockPos { y: to, ..column };
            copy_block((old, from.index()), to.index(), section);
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
    /// Brings the surface of a column from its height, that of `top`, to another one. With snow,
    /// `layer` is its place in the list of layers.
    fn reshape(
        &self,
        top: BlockPos,
        target: i32,
        layer: usize,
        land: &Terrain<'_>,
        new: &mut [SectionContent],
    ) {
        let (low, high) = (self.area.min().y, self.area.max().y);
        let at = |y| BlockPos { y, ..top };
        let state = |y| land.old.state(at(y));
        let is = |y, states: &StateSet| state(y).is_some_and(|state| states.contains(state));
        let is_layer = |y| {
            let layers = self.snow.iter().flat_map(|snow| &snow.layers);
            state(y).is_some_and(|state| layers.clone().any(|&layer| layer == state))
        };

        let ground = (1..LAYER)
            .take_while(|down| top.y - down >= low && land.is_ground(at(top.y - down)))
            .count();
        let bottom = top.y - i32::try_from(ground).unwrap_or(0);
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
                other && !land.is_ground(at(y)) || is_layer(y)
            })
            .count();
        let plants = i32::try_from(plants).unwrap_or(0);
        let above = state(top.y + plants + 1)
            .filter(|&state| self.states.open.contains(state))
            .unwrap_or(self.states.air);
        // No snow lies under water.
        let snow = self.snow.as_ref();
        let snow = snow.filter(|_| !self.states.liquid.contains(above));
        // They make no room for themselves; where something is in the way, they are gone.
        let is_free = |to| to <= high && (to <= top.y + plants || is(to, &self.states.open));

        // What becomes snow has no use for the block that would come there.
        let kept = snow.map_or(target, |snow| target.saturating_sub(snow.below));
        if by != 0 {
            for y in bottom..bottom + by {
                land.put(at(y), under, new);
            }
            for y in bottom.max(low - by)..=top.y.min(kept.saturating_sub(by)) {
                land.move_block(top, y, y + by, new);
            }
        }
        let mut covered = 0;
        if let Some(snow) = snow {
            for y in kept.saturating_add(1).max(low)..=target {
                land.put(at(y), snow.block, new);
            }
            if is_free(target + 1)
                && let Some(&layer) = snow.layers.get(layer)
            {
                land.put(at(target + 1), layer, new);
                covered = 1;
            }
        } else {
            covered = plants;
            for y in top.y + 1..=top.y + plants {
                if by != 0 && is_free(y + by) {
                    land.move_block(top, y, y + by, new);
                }
            }
        }
        for y in target + covered + 1..=top.y + plants {
            land.put(at(y), above, new);
        }
    }

    /// The block that carries the snow of a column, and its new height with the place of the layer
    /// on it; without snow the highest block and its new height. `None` if the column stays.
    fn goal(
        &self,
        top: BlockPos,
        heights: &Heights,
        land: &Terrain<'_>,
    ) -> Option<(BlockPos, i32, usize)> {
        let Some(snow) = &self.snow else {
            let target = heights.get(top.x, top.z, 1.0);
            return (target != top.y).then_some((top, target, 0));
        };
        let state = land.old.state(top)?;
        let is_layer = snow.layers.contains(&state);
        let base = top.offset([0, -i32::from(is_layer), 0]);
        let parts = heights.get(top.x, top.z, LAYERS);
        let target = parts.div_euclid(8);
        // A layer at the bottom has nothing below it that could go lower.
        let is_inside = land.is_ground(base) && target >= self.area.min().y;
        let layer = usize::try_from(parts.rem_euclid(8)).unwrap_or(0);
        is_inside.then_some((base, target.min(self.area.max().y), layer))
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
                if let Some(Goal(goal)) = &self.goal {
                    let Some(height) = goal(x, z, heights.at(x, z)) else {
                        continue;
                    };
                    #[allow(clippy::cast_precision_loss, reason = "heights are below 2^20")]
                    let (low, high) = (self.area.min().y as f32, self.area.max().y as f32);
                    heights.set(x, z, height.clamp(low, high));
                }
                if land.is_ground(top)
                    && let Some((base, target, layer)) = self.goal(top, &heights, &land)
                {
                    self.reshape(base, target, layer, &land, new);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::common::nbt::{Compound, EncodedCompound};
    use crate::common::section::BlockEntity;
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
            self.smooth_as(area, iterations, None);
        }

        /// With blocks of snow below its layers, if a number of them is given.
        fn smooth_as(&mut self, area: BlockBox, iterations: u32, snow: Option<u32>) {
            let ground = match snow {
                Some(_) => snowy_ground(&self.table),
                None => natural_ground(&self.table),
            };
            let ground = ground.into_mask(&self.table);
            let mut smooth = Smooth::new(area, iterations, ground, (&self.table, Arc::default()));
            if let Some(blocks) = snow {
                smooth = smooth.with_snow(blocks, &self.table).unwrap();
            }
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

    /// The heights of the columns of a box after some passes, each computed by itself.
    fn slowly(
        area: &BlockBox,
        iterations: u32,
        old: impl Fn(i32, i32) -> f64,
    ) -> HashMap<(i32, i32), f64> {
        let (min, max) = (area.min(), area.max());
        let mut heights = HashMap::new();
        for (x, z) in (min.x..=max.x).flat_map(|x| (min.z..=max.z).map(move |z| (x, z))) {
            heights.insert((x, z), old(x, z));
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
        heights
    }

    #[test]
    fn layers_of_snow_show_the_fraction_of_the_height() {
        for (seed, iterations, blocks) in [(1, 1, 1), (2, 4, 0), (3, 2, 3)] {
            let mut rng = Rng::new(seed);
            let mut rough = || (0..64 * 64).map(|_| rng.below(8)).collect::<Vec<_>>();
            let (tops, layers) = (rough(), rough());
            let of = |list: &[u32], x: i32, z: i32| {
                i32::try_from(list[usize::try_from((x + 24) * 64 + z + 24).unwrap()]).unwrap()
            };
            let mut land = Land::new(|x, z| 20 + of(&tops, x, z));
            // Seven of eight columns have snow already: 1 to 7 layers.
            for (x, z) in (-24..40).flat_map(|x| (-24..40).map(move |z| (x, z))) {
                let layers = of(&layers, x, z);
                if layers > 0 {
                    let y = 21 + of(&tops, x, z);
                    land.set([x, y, z], &format!("snow[layers={layers}]"));
                }
            }
            let height = |x, z| {
                let layers = of(&layers, x, z).max(1) - 1;
                f64::from(20 + of(&tops, x, z)) + f64::from(layers) / 8.0
            };
            let area = area([-9, 10, 3], [21, 45, 30]);
            land.smooth_as(area, iterations, Some(blocks));
            for ((x, z), wanted) in slowly(&area, iterations, height) {
                let top = land.height(x, z);
                let column = land.column(x, z, top - 4..=top + 2);
                let layers = column[5].strip_prefix("snow[layers=").unwrap();
                let layers: i32 = layers.trim_end_matches(']').parse().unwrap();
                let found = f64::from(top) + f64::from(layers - 1) / 8.0;
                assert!(
                    (found - wanted).abs() < 0.063,
                    "seed {seed}, {x} {z}: {found} instead of {wanted}"
                );
                assert_eq!(column[6], "air");
                let snow = column[..5].iter().filter(|name| *name == "snow_block");
                assert_eq!(snow.count(), usize::try_from(blocks).unwrap(), "{column:?}");
            }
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
            land.smooth(area, iterations);

            let heights = slowly(&area, iterations, |x, z| f64::from(old(x, z)));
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
