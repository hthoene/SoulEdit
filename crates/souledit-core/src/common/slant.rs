//! Turns by any angle, for what quarter turns cannot say.

use super::pos::{BlockBox, BlockIndex, BlockPos, SECTION_BLOCKS, SectionPos};
use super::section::BlockSet;
use super::state::{Axis, Direction, StateId, StateTable, Turn};

/// How something is turned and mirrored: exactly if quarter turns are enough, else by a matrix.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// The quarter turns, or those that come closest.
    turn: Turn,
    slant: Option<Slant>,
}

/// A turn by any angle, perhaps with a mirror.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slant {
    /// Where east, up and south end up: at right angles to each other, each of length 1.
    images: [[f64; 3]; 3],
}

/// A slant in whole numbers, which goes from the blocks of the turned box to their sources. The
/// same block always has the same source, whichever way it is computed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lattice {
    slant: Slant,
    /// The images of the slant as multiples of 2^-32.
    images: [[i64; 3]; 3],
}

/// Where the blocks of a section come from.
pub(crate) struct Sources {
    /// The place of each block in the section it comes from.
    pub places: [BlockIndex; SECTION_BLOCKS],
    /// The sections, and what comes from there.
    pub parts: Vec<(SectionPos, BlockSet)>,
}

/// Closer than this to a quarter turn is one.
const EXACT: f64 = 1e-9;

/// So much larger is a box taken, so that nothing that is rounded away costs a layer.
const SPARE: f64 = 1e-6;

const BITS: u32 = 32;

impl Default for Sources {
    fn default() -> Self {
        Self {
            places: [BlockIndex::at(0, 0, 0); SECTION_BLOCKS],
            parts: Vec::new(),
        }
    }
}

impl From<Turn> for Pose {
    fn from(turn: Turn) -> Self {
        Self { turn, slant: None }
    }
}

impl From<Slant> for Pose {
    fn from(slant: Slant) -> Self {
        let turn = slant.nearest_turn();
        let is_exact = slant.distance(turn) < EXACT;
        Self {
            turn,
            slant: (!is_exact).then_some(slant),
        }
    }
}

impl Pose {
    /// Changes nothing.
    pub const IDENTITY: Self = Self {
        turn: Turn::IDENTITY,
        slant: None,
    };

    /// So many degrees around an axis, clockwise as [`Turn::around`] counts.
    pub fn around(axis: Axis, degrees: f64) -> Self {
        let degrees = degrees.rem_euclid(360.0);
        #[allow(clippy::cast_possible_truncation, reason = "between 0 and 4")]
        let quarters = (degrees / 90.0) as i32;
        let quarter = Turn::around(axis, 1);
        let (sin, cos) = (degrees - f64::from(quarters) * 90.0)
            .to_radians()
            .sin_cos();
        let images = Turn::IDENTITY.images().map(|side| {
            let (from, to) = (side.offset(), quarter.direction(side).offset());
            if from == to {
                return from.map(f64::from);
            }
            std::array::from_fn(|i| cos * f64::from(from[i]) + sin * f64::from(to[i]))
        });
        // The whole quarters by themselves, so that angles a quarter apart differ in nothing else.
        Self::from(Slant { images }).then(Turn::around(axis, quarters))
    }

    /// The quarter turns, or those that come closest.
    pub const fn turn(&self) -> Turn {
        self.turn
    }

    /// What quarter turns cannot say; `None` if they say all.
    pub const fn slant(&self) -> Option<&Slant> {
        self.slant.as_ref()
    }

    /// This one, then `next`.
    #[must_use]
    pub fn then(self, next: impl Into<Self>) -> Self {
        let next = next.into();
        if self.slant.is_none() && next.slant.is_none() {
            return self.turn.then(next.turn).into();
        }
        let own = self.slant.unwrap_or_else(|| Slant::of(self.turn));
        Slant {
            images: own.images.map(|image| next.vector(image)),
        }
        .into()
    }

    /// Where a point ends up that is so far (x, y, z) from the centre.
    pub fn vector(&self, from: [f64; 3]) -> [f64; 3] {
        let exact = || self.turn.vector(from);
        self.slant.map_or_else(exact, |slant| slant.vector(from))
    }

    /// Where a block ends up that is so far (x, y, z) from the centre: with a slant the one that
    /// its middle comes to lie in.
    pub fn offset(&self, from: [i32; 3]) -> [i32; 3] {
        let Some(slant) = &self.slant else {
            return self.turn.offset(from);
        };
        slant.vector(from.map(f64::from)).map(nearest)
    }

    /// Where somebody looks after the turn who looked at yaw and pitch, in the game's degrees.
    pub fn view(&self, view: [f32; 2]) -> [f32; 2] {
        let exact = || self.turn.view(view);
        self.slant.map_or_else(exact, |slant| slant.view(view))
    }

    /// The way back from the turned blocks to their sources, in whole numbers.
    pub(crate) fn lattice(&self) -> Lattice {
        let exact = || Slant::of(self.turn);
        self.slant.unwrap_or_else(exact).lattice()
    }

    /// The box that a box covers whose blocks are so far from the centre.
    pub fn bounds(&self, of: &BlockBox) -> BlockBox {
        let numbers = |at: BlockPos| [at.x, at.y, at.z];
        let (min, max) = (numbers(of.min()), numbers(of.max()));
        let block = |[x, y, z]: [i32; 3]| BlockPos::new(x, y, z);
        let Some(slant) = &self.slant else {
            let corners = [min, max].map(|corner| block(self.turn.offset(corner)));
            return BlockBox::new(corners[0], corners[1]);
        };
        // From edge to edge, so half a block more to each side.
        let half: [f64; 3] =
            std::array::from_fn(|i| f64::midpoint(f64::from(max[i]) - f64::from(min[i]), 1.0));
        let middle = std::array::from_fn(|i| f64::midpoint(min[i].into(), max[i].into()));
        let middle = slant.vector(middle);
        let reach: [f64; 3] = std::array::from_fn(|to| {
            let parts = slant.images.iter().zip(half);
            parts.map(|(image, half)| image[to].abs() * half).sum()
        });
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a cast to a smaller number stops at its limits"
        )]
        let [low, high] = [
            std::array::from_fn(|i| (middle[i] - reach[i] - SPARE).ceil() as i32),
            std::array::from_fn(|i| (middle[i] + reach[i] + SPARE).floor() as i32),
        ];
        BlockBox::new(block(low), block(high))
    }
}

impl Slant {
    /// The one that brings east, up and south there. `None` if it would change lengths or angles.
    pub fn from_images(images: [[f64; 3]; 3]) -> Option<Self> {
        let is_right = (0..3).all(|a| {
            (0..3).all(|b| {
                let should = if a == b { 1.0 } else { 0.0 };
                (dot(images[a], images[b]) - should).abs() < 1e-6
            })
        });
        is_right.then_some(Self { images })
    }

    /// Where east, up and south end up.
    pub const fn images(&self) -> [[f64; 3]; 3] {
        self.images
    }

    fn of(turn: Turn) -> Self {
        Self {
            images: turn.images().map(|side| side.offset().map(f64::from)),
        }
    }

    fn vector(&self, from: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|to| {
            let [east, up, south] = self.images;
            from[0] * east[to] + from[1] * up[to] + from[2] * south[to]
        })
    }

    /// The quarter turns that come closest. Between two that are equally close it always goes the
    /// same way, seen from the result: a quarter turn more here is one more there.
    fn nearest_turn(&self) -> Turn {
        // Far less than any difference that counts, far more than what is rounded away.
        const LEAN: f64 = 1e-6;
        let sides = Direction::ALL.into_iter();
        let all = sides.flat_map(|east| {
            Direction::ALL.into_iter().flat_map(move |up| {
                let souths = Direction::ALL.into_iter();
                souths.filter_map(move |south| Turn::from_images([east, up, south]))
            })
        });
        let closeness = |turn: &Turn| {
            let sides = turn.images().map(|side| side.offset().map(f64::from));
            let part = |from: usize, to: usize| dot(self.images[from], sides[to]);
            // What is left to turn around x, y and z.
            let left = (part(1, 2) - part(2, 1)) * 0.5
                + (part(2, 0) - part(0, 2))
                + (part(0, 1) - part(1, 0)) * 0.25;
            part(0, 0) + part(1, 1) + part(2, 2) + left * LEAN
        };
        let nearest = all.max_by(|a, b| closeness(a).total_cmp(&closeness(b)));
        nearest.unwrap_or(Turn::IDENTITY)
    }

    /// The largest difference to quarter turns in any number.
    fn distance(&self, turn: Turn) -> f64 {
        let exact = Self::of(turn).images.into_iter().flatten();
        let own = self.images.into_iter().flatten();
        own.zip(exact)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max)
    }

    fn view(&self, [yaw, pitch]: [f32; 2]) -> [f32; 2] {
        let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
        let up = self.images[1][1];
        let is_upright = up.abs() > 1.0 - EXACT;
        // Whoever looks straight up still has a yaw, which only the level part shows.
        let level = if is_upright { 1.0 } else { pitch.cos() };
        let from = [-yaw.sin() * level, -pitch.sin(), yaw.cos() * level];
        let [x, y, z] = self.vector(from);
        let pitch = if is_upright {
            pitch * up.signum()
        } else {
            -y.clamp(-1.0, 1.0).asin()
        };
        #[allow(clippy::cast_possible_truncation, reason = "degrees of a circle")]
        [(-x).atan2(z), pitch].map(|angle| angle.to_degrees() as f32)
    }

    /// Its way back in whole numbers.
    pub(crate) fn lattice(&self) -> Lattice {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            reason = "none is longer than 1"
        )]
        let whole = |part: f64| (part * (1_i64 << BITS) as f64).round() as i64;
        Lattice {
            slant: *self,
            images: self.images.map(|image| image.map(whole)),
        }
    }
}

impl Lattice {
    /// What a step along x, y or z adds to the source, to be summed up for [`block`](Self::block).
    pub fn part(&self, axis: usize, steps: i32) -> [i64; 3] {
        self.images
            .map(|image| image[axis].wrapping_mul(steps.into()))
    }

    /// The block a sum of parts lies in.
    pub fn block(sum: [i64; 3]) -> [i32; 3] {
        #[allow(clippy::cast_possible_truncation, reason = "sources lie in the world")]
        sum.map(|part| (part.wrapping_add(1 << (BITS - 1)) >> BITS) as i32)
    }

    /// Looks up where the blocks of `set` come from, whose coordinates are so far from the centre.
    /// Those whose source lies outside of a box around the centre come from nowhere.
    pub fn look_up(
        &self,
        own: [[i32; 16]; 3],
        set: &BlockSet,
        (center, inside): (BlockPos, &BlockBox),
        sources: &mut Sources,
    ) {
        let Sources { places, parts } = sources;
        parts.clear();
        let mut last = 0;
        let [xs, ys, zs]: [[[i64; 3]; 16]; 3] =
            std::array::from_fn(|axis| own[axis].map(|own| self.part(axis, own)));
        let add = |a: [i64; 3], b: [i64; 3]| -> [i64; 3] {
            std::array::from_fn(|axis| a[axis].wrapping_add(b[axis]))
        };
        for row in (0..SECTION_BLOCKS).step_by(16) {
            let Some(first) = BlockIndex::new(row) else {
                continue;
            };
            let mut left = set.row(first);
            let start = add(ys[row >> 8], zs[row >> 4 & 15]);
            while left != 0 {
                let x = left.trailing_zeros() as usize;
                left &= left - 1;
                let [east, up, south] = Self::block(add(start, xs[x]));
                if !inside.contains(BlockPos::new(east, up, south)) {
                    continue;
                }
                let there = center.offset([east, up, south]);
                places[row + x] = there.index();
                let section = there.section();
                if parts.get(last).is_none_or(|(known, _)| *known != section) {
                    let known = parts.iter().position(|(known, _)| *known == section);
                    last = known.unwrap_or_else(|| {
                        parts.push((section, BlockSet::EMPTY));
                        parts.len() - 1
                    });
                }
                if let Some(block) = BlockIndex::new(row + x) {
                    parts[last].1.insert(block);
                }
            }
        }
    }

    /// The source of a block, both counted from the centre.
    pub fn source(&self, block: [i32; 3]) -> [i32; 3] {
        let parts: [_; 3] = std::array::from_fn(|axis| self.part(axis, block[axis]));
        Self::block(std::array::from_fn(|i| {
            parts[0][i] + parts[1][i] + parts[2][i]
        }))
    }

    /// Of all blocks with a source, the one nearest to where it really comes to lie. `None` if it
    /// is the source of none.
    pub fn home(&self, source: [i32; 3]) -> Option<[i32; 3]> {
        let exact = self.slant.vector(source.map(f64::from));
        let middle = exact.map(nearest);
        let steps = -1..=1;
        let around = steps.clone().flat_map(|y| {
            let steps = steps.clone();
            steps
                .clone()
                .flat_map(move |z| steps.clone().map(move |x| [x, y, z]))
        });
        let around = around.map(|step| std::array::from_fn(|i| middle[i] + step[i]));
        let distance = |block: &[i32; 3]| {
            let away: [f64; 3] = std::array::from_fn(|i| f64::from(block[i]) - exact[i]);
            dot(away, away)
        };
        around
            .filter(|&block| self.source(block) == source)
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }
}

impl StateTable {
    /// The state a block has in a pose. With a slant it faces the nearest quarter turn, and what
    /// has sixteen directions the nearest of them. Compares names, as [`turned`](Self::turned).
    pub fn posed(&self, state: StateId, pose: &Pose) -> StateId {
        let turned = self.turned(state, pose.turn);
        let Some((slant, block)) = pose.slant.zip(self.block_of(state)) else {
            return turned;
        };
        let steps = |property| {
            let steps: u8 = block.value(state, property)?.parse().ok()?;
            (steps < 16).then_some(steps)
        };
        let new = block.property("rotation").and_then(|property| {
            // On its side there is no such direction.
            let up = pose.turn.direction(Direction::Up).axis();
            let steps = steps(property).filter(|_| up == Axis::Y)?;
            let [yaw, _] = slant.view([f32::from(steps) * 22.5, 0.0]);
            // Exactly between two always goes the same way.
            #[allow(clippy::cast_possible_truncation, reason = "between -9 and 9")]
            let steps = (yaw / 22.5 + 1e-3).round() as i32;
            block.with(turned, property, &steps.rem_euclid(16).to_string())
        });
        new.unwrap_or(turned)
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a cast to a smaller number stops at its limits"
)]
fn nearest(at: f64) -> i32 {
    at.round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::state::{Block, DataVersion, StateTableBuilder};
    use crate::common::testing::block_states;
    use crate::sim::states;

    /// A sign with all its directions, the first one being 0.
    fn signs() -> StateTable {
        let steps: Vec<_> = (0..16).map(|step| step.to_string()).collect();
        let steps: Vec<_> = steps.iter().map(String::as_str).collect();
        let first = StateId::new(0).unwrap();
        let all = block_states("a:sign", &[], &[("rotation", &steps)]);
        let mut builder = StateTableBuilder::new(DataVersion(1));
        builder.add_block("a:sign", first, first, all).unwrap();
        builder.finish().unwrap()
    }

    #[test]
    fn angles_add_up_to_exact_quarter_turns() {
        for axis in [Axis::X, Axis::Y, Axis::Z] {
            for (degrees, times) in [(45.0, 4), (30.0, 6), (0.1, 1800), (-22.5, 8)] {
                let step = Pose::around(axis, degrees);
                assert!(step.slant().is_some());
                let all = (0..times).fold(Pose::IDENTITY, |pose, _| pose.then(step));
                assert_eq!(all, Turn::around(axis, 2).into(), "{axis:?} {degrees}");
                let back = step.then(Pose::around(axis, -degrees));
                assert_eq!(back, Pose::IDENTITY);
            }
            for quarters in -5..5 {
                let pose = Pose::around(axis, f64::from(quarters) * 90.0);
                assert_eq!(pose, Turn::around(axis, quarters).into());
            }
        }
    }

    #[test]
    fn a_quarter_turn_more_changes_nothing_else() {
        let tables = [states(), signs()];
        for degrees in [45.0, 11.25, 30.0, 80.0] {
            let one = Pose::around(Axis::Y, degrees);
            for quarters in 0..4 {
                let quarter = Turn::around(Axis::Y, quarters);
                let more = Pose::around(Axis::Y, degrees + f64::from(quarters) * 90.0);
                assert_eq!(more.turn(), one.turn().then(quarter), "{degrees}");
                for table in &tables {
                    // The sign of the simulated server knows only two directions.
                    let is_whole = |&state: &StateId| {
                        table.block_of(state).map(Block::name) != Some("minecraft:oak_sign")
                    };
                    for state in table.states().filter(is_whole) {
                        let expected = table.turned(table.posed(state, &one), quarter);
                        assert_eq!(table.posed(state, &more), expected);
                    }
                }
            }
        }
    }

    #[test]
    fn signs_take_the_nearest_sixteenth() {
        let table = signs();
        let sign = |steps: i32| table.parse(&format!("a:sign[rotation={steps}]")).unwrap();
        for (degrees, steps) in [(45.0, 2), (30.0, 1), (100.0, 4), (-45.0, 14)] {
            let pose = Pose::around(Axis::Y, degrees);
            assert_eq!(table.posed(sign(0), &pose), sign(steps), "{degrees}");
            assert_eq!(table.posed(sign(15), &pose), sign((steps + 15) % 16));
        }
    }

    #[test]
    fn views_turn_by_the_angle() {
        let pose = Pose::around(Axis::Y, 30.0);
        for (view, expected) in [([10.0, 20.0], [40.0, 20.0]), ([0.0, 90.0], [30.0, 90.0])] {
            let turned = pose.view(view);
            assert!((0..2).all(|i| (turned[i] - expected[i]).abs() < 1e-3));
        }
    }
}
