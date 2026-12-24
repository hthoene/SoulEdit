//! Lines and curves through points, as thick as wanted.

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use super::Shape;
use super::rows::span;
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, ChunkPos, SectionPos};
use crate::common::section::BlockSet;

/// Straight lines from point to point, or a smooth curve through all of them. Which blocks that
/// are is found out when the first section is asked for.
#[derive(Debug)]
pub struct Path {
    /// The line goes straight from one to the next.
    corners: Vec<BlockPos>,
    radius: f64,
    bounds: BlockBox,
    sections: OnceLock<HashMap<SectionPos, BlockSet>>,
}

impl Path {
    /// Straight lines, without gaps on the longest axis. `radius` is that of a ball around each of
    /// their blocks: 0 is one block. `None` without a point.
    pub fn straight(points: &[BlockPos], radius: f64) -> Option<Self> {
        Some(Self {
            corners: points.to_vec(),
            radius,
            bounds: around(points)?.grown(whole(radius + 0.5)),
            sections: OnceLock::new(),
        })
    }

    /// A smooth curve through the points in their order (centripetal Catmull-Rom). Two points give
    /// a straight line.
    pub fn curved(points: &[BlockPos], radius: f64) -> Option<Self> {
        let mut points = points.to_vec();
        points.dedup();
        if points.len() < 3 {
            return Self::straight(&points, radius);
        }
        let last = points.len() - 1;
        let place = |at: usize| [points[at].x, points[at].y, points[at].z].map(f64::from);
        let mut corners = vec![points[0]];
        for from in 0..last {
            let (start, end) = (place(from), place(from + 1));
            // Beyond the ends the curve goes on as it came.
            let before = match from {
                0 => mirrored(start, end),
                _ => place(from - 1),
            };
            let after = match from + 1 {
                end_at if end_at == last => mirrored(end, start),
                at => place(at + 1),
            };
            // More steps than blocks, so that they lie close together.
            let steps = whole(distance(start, end) * 2.0).max(1);
            corners.extend((1..steps).map(|step| {
                let at = f64::from(step) / f64::from(steps);
                nearest(between([before, start, end, after], at))
            }));
            corners.push(points[from + 1]);
        }
        corners.dedup();
        Self::straight(&corners, radius)
    }

    /// The blocks along the middle; those of the corners may come twice.
    fn middle(&self) -> impl Iterator<Item = BlockPos> + '_ {
        let start = self.corners.first().copied();
        start.into_iter().chain(
            self.corners
                .windows(2)
                .flat_map(|pair| line(pair[0], pair[1])),
        )
    }

    fn find(&self) -> HashMap<SectionPos, BlockSet> {
        thickened(self.middle(), self.radius)
    }
}

impl Shape for Path {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let by = signed(whole(self.radius + 0.5));
        let (mut chunks, mut last) = (BTreeSet::new(), None);
        for block in self.middle() {
            let near = [
                (block.x - by) >> 4,
                (block.x + by) >> 4,
                (block.z - by) >> 4,
                (block.z + by) >> 4,
            ];
            if last.replace(near) != Some(near) {
                let [west, east, north, south] = near;
                chunks.extend((west..=east).flat_map(|x| (north..=south).map(move |z| (x, z))));
            }
        }
        Some(
            chunks
                .into_iter()
                .map(|(x, z)| ChunkPos::new(x, z))
                .collect(),
        )
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let sections = self.sections.get_or_init(|| self.find());
        sections.get(&section).cloned().unwrap_or(BlockSet::EMPTY)
    }
}

/// All blocks of the balls of a radius around these ones.
pub(super) fn thickened(
    middle: impl Iterator<Item = BlockPos>,
    radius: f64,
) -> HashMap<SectionPos, BlockSet> {
    let mut sections: HashMap<SectionPos, BlockSet> = HashMap::new();
    // The rows along x of the ball: how far they are away and how far they reach.
    let square = (radius + 0.5).powi(2);
    let by = signed(whole(radius + 0.5));
    let mut rows = Vec::new();
    for (y, z) in (-by..=by).flat_map(|y| (-by..=by).map(move |z| (y, z))) {
        let left = square - f64::from(y).powi(2) - f64::from(z).powi(2);
        if left >= 0.0 {
            rows.push((y, z, signed(whole(left.sqrt()))));
        }
    }
    for block in middle {
        for &(y, z, reach) in &rows {
            let (low, high) = (block.x - reach, block.x + reach);
            let row = BlockPos::new(low, block.y + y, block.z + z);
            for x in low >> 4..=high >> 4 {
                let section = SectionPos { x, ..row.section() };
                let first = i64::from(x) * 16;
                let bits = span(i64::from(low) - first, i64::from(high) - first);
                let set = sections.entry(section).or_insert(BlockSet::EMPTY);
                let at = BlockIndex::at(0, row.y, row.z);
                set.set_row(at, set.row(at) | bits);
            }
        }
    }
    sections
}

/// The box around blocks, `None` without one.
pub(super) fn around(blocks: &[BlockPos]) -> Option<BlockBox> {
    let first = *blocks.first()?;
    let boxes = blocks.iter().map(|&at| BlockBox::new(at, at));
    Some(boxes.fold(BlockBox::new(first, first), |all, own| all.union(&own)))
}

/// How a curve bends at its points (after Kochanek and Bartels). All 0 is an even curve, each goes
/// from -1 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bend {
    /// 1 is straight from point to point, -1 a wide bow.
    pub tension: f64,
    /// Whether it bends more before a point or after it.
    pub bias: f64,
    /// Whether it has corners, inwards or outwards.
    pub continuity: f64,
}

/// The blocks along a curve through the points, close to each other.
pub fn bent(points: &[BlockPos], bend: Bend) -> Vec<BlockPos> {
    let mut points = points.to_vec();
    points.dedup();
    let place = |at: usize| [points[at].x, points[at].y, points[at].z].map(f64::from);
    let last = points.len().saturating_sub(1);
    let Bend {
        tension,
        bias,
        continuity,
    } = bend;
    // How the curve leaves the point (`side` 1) or comes to it (-1).
    let slope = |at: usize, side: f64| -> [f64; 3] {
        let (before, own, after) = (at.saturating_sub(1), place(at), (at + 1).min(last));
        let (before, after) = (place(before), place(after));
        let turn = side * continuity;
        std::array::from_fn(|axis| {
            let (came, goes) = (own[axis] - before[axis], after[axis] - own[axis]);
            (1.0 - tension) / 2.0
                * ((1.0 + bias) * (1.0 + turn) * came + (1.0 - bias) * (1.0 - turn) * goes)
        })
    };
    let mut curve: Vec<BlockPos> = points.first().copied().into_iter().collect();
    for from in 0..last {
        let (start, end) = (place(from), place(from + 1));
        let (leaves, comes) = (slope(from, 1.0), slope(from + 1, -1.0));
        let steps = whole(distance(start, end) * 2.0).max(1);
        for step in 1..=steps {
            let t = f64::from(step) / f64::from(steps);
            let (square, cube) = (t * t, t * t * t);
            let at = nearest(std::array::from_fn(|axis| {
                (2.0 * cube - 3.0 * square + 1.0) * start[axis]
                    + (cube - 2.0 * square + t) * leaves[axis]
                    + (3.0 * square - 2.0 * cube) * end[axis]
                    + (cube - square) * comes[axis]
            }));
            let from = curve.last().copied().unwrap_or(at);
            curve.extend(line(from, at));
        }
    }
    curve
}

/// The corners of a rope that hangs between two blocks and is `slack` times as long as the way from
/// one to the other, but no shorter than that.
pub fn hanging(from: BlockPos, to: BlockPos, slack: f64) -> Vec<BlockPos> {
    let place = |at: BlockPos| [at.x, at.y, at.z].map(f64::from);
    let (start, end) = (place(from), place(to));
    let length = distance(start, end) * slack.max(1.0);
    let rise = end[1] - start[1];
    let (dx, dz) = (end[0] - start[0], end[2] - start[2]);
    let wide = dx.hypot(dz);
    if slack <= 1.0 {
        return vec![from, to];
    }
    if wide < 0.5 {
        // Straight down and up again.
        let lowest = [start[0], (start[1] + end[1] - length) / 2.0, start[2]];
        return vec![from, nearest(lowest), to];
    }
    // The curve is `a * cosh((x - middle) / a)`. `half` is `wide / 2a`, for which
    // `sinh(half) / half` has to be this ratio.
    let ratio = (length * length - rise * rise).max(0.0).sqrt() / wide;
    let (mut low, mut high) = (1e-6_f64, 1.0_f64);
    while high.sinh() / high < ratio && high < 700.0 {
        high *= 2.0;
    }
    for _ in 0..60 {
        let half = f64::midpoint(low, high);
        if half.sinh() / half < ratio {
            low = half;
        } else {
            high = half;
        }
    }
    let half = f64::midpoint(low, high);
    let a = wide / (2.0 * half);
    let middle = wide / 2.0 - a * (rise / (2.0 * a * half.sinh())).asinh();
    let first = (middle / a).cosh();
    // Steep ropes need more steps than blocks lie below them.
    let steps = whole(length * 2.0).max(1);
    let mut corners: Vec<_> = (0..=steps)
        .map(|step| {
            // Closer together towards the ends, where it is steeper.
            let turn = std::f64::consts::PI * f64::from(step) / f64::from(steps);
            let along = f64::midpoint(1.0, -turn.cos());
            let x = along * wide;
            let y = start[1] + a * (((x - middle) / a).cosh() - first);
            nearest([start[0] + dx * along, y, start[2] + dz * along])
        })
        .collect();
    corners.dedup();
    if let Some(end) = corners.last_mut() {
        *end = to;
    }
    corners
}

/// The blocks a straight line passes most closely, one for each step along its longest axis,
/// without the first.
fn line(from: BlockPos, to: BlockPos) -> impl Iterator<Item = BlockPos> {
    let ways = [(from.x, to.x), (from.y, to.y), (from.z, to.z)]
        .map(|(from, to)| i64::from(to) - i64::from(from));
    let steps = ways.iter().map(|way| way.abs()).max().unwrap_or(0);
    (1..=steps).map(move |step| {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "between two coordinates that fit"
        )]
        let along = |way: i64| ((2 * way * step + steps).div_euclid(2 * steps)) as i32;
        from.offset(ways.map(along))
    })
}

pub(super) fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let squares = a.iter().zip(b).map(|(a, b)| (a - b).powi(2));
    squares.sum::<f64>().sqrt()
}

/// The place as far behind `at` as `from` is before it.
fn mirrored(at: [f64; 3], from: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| 2.0 * at[axis] - from[axis])
}

/// The place between the second and the third of four points, `at` being 0 to 1: the pyramid of
/// Barry and Goldman, with the roots of the distances as knots.
fn between(points: [[f64; 3]; 4], at: f64) -> [f64; 3] {
    let mut knots = [0.0; 4];
    for next in 1..4 {
        let way = distance(points[next - 1], points[next]).sqrt();
        // Neighbours are never the same block.
        knots[next] = knots[next - 1] + way.max(1.0);
    }
    let time = knots[1] + (knots[2] - knots[1]) * at;
    let mix = |a: [f64; 3], b: [f64; 3], from: f64, to: f64| -> [f64; 3] {
        let share = (time - from) / (to - from);
        std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * share)
    };
    let [one, two, three, four] = points;
    let [first, second, third, last] = knots;
    let (a, b, c) = (
        mix(one, two, first, second),
        mix(two, three, second, third),
        mix(three, four, third, last),
    );
    let (left, right) = (mix(a, b, first, third), mix(b, c, second, last));
    mix(left, right, second, third)
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a cast to a smaller number stops at its limits"
)]
fn nearest(at: [f64; 3]) -> BlockPos {
    let [x, y, z] = at.map(|n| n.round() as i32);
    BlockPos::new(x, y, z)
}

/// The whole number below; casts stop at the limits.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast to a smaller number stops at its limits"
)]
pub(super) fn whole(number: f64) -> u32 {
    number as u32
}

fn signed(number: u32) -> i32 {
    i32::try_from(number).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::shape::Ellipsoid;
    use crate::common::testing::Rng;

    #[test]
    fn a_rope_hangs_and_is_as_long_as_told() {
        let from = BlockPos::new(0, 80, 0);
        for (to, slack) in [
            (BlockPos::new(30, 80, 0), 1.2),
            (BlockPos::new(20, 95, 10), 1.5),
        ] {
            let rope = hanging(from, to, slack);
            assert_eq!((rope[0], rope[rope.len() - 1]), (from, to));
            let place = |at: &BlockPos| [at.x, at.y, at.z].map(f64::from);
            // Every tenth, so that the steps between blocks do not count.
            let mut some: Vec<_> = rope.iter().step_by(10).collect();
            some.push(&to);
            let length: f64 = some
                .windows(2)
                .map(|pair| distance(place(pair[0]), place(pair[1])))
                .sum();
            let expected = distance(place(&from), place(&to)) * slack;
            assert!(
                (length / expected - 1.0).abs() < 0.08,
                "{length} {expected}"
            );
            assert!(rope.iter().any(|at| at.y < from.y.min(to.y)));
        }
        // Narrow and steep: nearly straight down 40 blocks and up again 20.
        let rope = hanging(from, BlockPos::new(2, 60, 1), 3.0);
        let lowest = rope.iter().map(|at| at.y).min().unwrap();
        assert!((39..=41).contains(&lowest), "{lowest}");
        let to = BlockPos::new(0, 70, 0);
        let lowest = BlockPos::new(0, 65, 0);
        assert_eq!(hanging(from, to, 2.0), [from, lowest, to]);
        assert_eq!(hanging(from, to, 1.0), [from, to]);
    }

    #[test]
    fn a_bent_curve_meets_its_points_without_gaps() {
        let points = [[0, 64, 0], [10, 70, 5], [20, 60, -5], [21, 60, -30]]
            .map(|[x, y, z]| BlockPos::new(x, y, z));
        let bend = |tension, bias, continuity| Bend {
            tension,
            bias,
            continuity,
        };
        for bend in [
            bend(0.0, 0.0, 0.0),
            bend(-1.0, 0.5, 1.0),
            bend(1.0, 0.0, 0.0),
        ] {
            let curve = bent(&points, bend);
            assert!(points.iter().all(|point| curve.contains(point)));
            assert!(curve.windows(2).all(|pair| {
                let [a, b] = [pair[0], pair[1]];
                (a.x.abs_diff(b.x))
                    .max(a.y.abs_diff(b.y))
                    .max(a.z.abs_diff(b.z))
                    == 1
            }));
        }
        assert_eq!(bent(&points[..1], Bend::default()), points[..1]);
        assert_eq!(bent(&[], Bend::default()), []);
    }

    fn blocks(shape: &dyn Shape) -> BTreeSet<(i32, i32, i32)> {
        let bounds = shape.bounds();
        let sections = bounds
            .chunks()
            .flat_map(|chunk| bounds.section_heights().map(move |y| chunk.section(y)));
        let mut found = BTreeSet::new();
        for section in sections {
            for block in shape.blocks_in(section).iter() {
                let at = section.block(block);
                assert!(bounds.contains(at), "{at:?} is outside {bounds:?}");
                found.insert((at.x, at.y, at.z));
            }
        }
        found
    }

    fn points(rng: &mut Rng, count: usize) -> Vec<BlockPos> {
        let mut next = || i32::try_from(rng.below(50)).unwrap() - 25;
        (0..count)
            .map(|_| BlockPos::new(next(), next(), next()))
            .collect()
    }

    #[test]
    fn a_line_has_one_block_for_each_step_and_passes_closely() {
        for seed in 0..60 {
            let mut rng = Rng::new(seed);
            let [from, to] = points(&mut rng, 2).try_into().unwrap();
            let found = blocks(&Path::straight(&[from, to], 0.0).unwrap());
            let ways = [to.x - from.x, to.y - from.y, to.z - from.z];
            let steps = ways.iter().map(|way| way.abs()).max().unwrap();
            assert_eq!(
                found.len(),
                steps.unsigned_abs() as usize + 1,
                "seed {seed}"
            );
            assert!(found.contains(&(from.x, from.y, from.z)));
            assert!(found.contains(&(to.x, to.y, to.z)));
            for step in 0..=steps {
                let share = f64::from(step) / f64::from(steps.max(1));
                let exact = [from.x, from.y, from.z]
                    .iter()
                    .zip(ways)
                    .map(|(&start, way)| f64::from(start) + f64::from(way) * share)
                    .collect::<Vec<_>>();
                let is_near = |&(x, y, z): &(i32, i32, i32)| {
                    let near = |n: i32, exact: f64| (f64::from(n) - exact).abs() <= 0.5 + 1e-9;
                    near(x, exact[0]) && near(y, exact[1]) && near(z, exact[2])
                };
                assert!(found.iter().any(is_near), "seed {seed}, step {step}");
            }
        }
    }

    #[test]
    fn a_thick_path_is_a_ball_around_each_block_of_the_thin_one() {
        for (seed, radius) in [(1, 1.0), (2, 2.5), (3, 6.0), (4, 9.2)] {
            let points = points(&mut Rng::new(seed), 4);
            for make in [Path::straight, Path::curved] {
                let thin = blocks(&make(&points, 0.0).unwrap());
                let thick = make(&points, radius).unwrap();
                let mut expected = BTreeSet::new();
                for (x, y, z) in thin {
                    let ball = Ellipsoid::new(BlockPos::new(x, y, z), [radius; 3]);
                    expected.extend(blocks(&ball));
                }
                assert_eq!(blocks(&thick), expected, "seed {seed}");
                let chunks = thick.chunks().unwrap();
                let is_listed =
                    |&(x, _, z): &(i32, i32, i32)| chunks.contains(&ChunkPos::new(x >> 4, z >> 4));
                assert!(expected.iter().all(is_listed), "seed {seed}");
            }
        }
    }

    #[test]
    fn a_curve_goes_through_its_points_without_gaps() {
        for seed in 0..40 {
            let points = points(&mut Rng::new(seed), 6);
            let curve = Path::curved(&points, 0.0).unwrap();
            let found = blocks(&curve);
            assert!(points.iter().all(|p| found.contains(&(p.x, p.y, p.z))));
            let middle: Vec<_> = curve.middle().collect();
            assert_eq!(
                (middle[0], *middle.last().unwrap()),
                (points[0], points[5]),
                "seed {seed}"
            );
            let is_beside = |pair: &[BlockPos]| {
                let [a, b] = [pair[0], pair[1]];
                a.x.abs_diff(b.x)
                    .max(a.y.abs_diff(b.y))
                    .max(a.z.abs_diff(b.z))
                    == 1
            };
            assert!(middle.windows(2).all(is_beside), "seed {seed}");
        }
        // On one line it stays there.
        let row = [0, 10, 14, 40].map(|x| BlockPos::new(x, 5, -3));
        assert_eq!(blocks(&Path::curved(&row, 0.0).unwrap()).len(), 41);
        assert!(Path::curved(&[], 1.0).is_none());
        assert_eq!(blocks(&Path::curved(&row[..1], 1.0).unwrap()).len(), 19);
    }
}
