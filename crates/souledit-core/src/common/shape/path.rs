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
        let first = *points.first()?;
        let bounds = points.iter().fold(BlockBox::new(first, first), |all, &p| {
            all.union(&BlockBox::new(p, p))
        });
        Some(Self {
            corners: points.to_vec(),
            radius,
            bounds: bounds.grown(whole(radius + 0.5)),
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
        let mut sections: HashMap<SectionPos, BlockSet> = HashMap::new();
        // The rows along x of the ball: how far they are away and how far they reach.
        let square = (self.radius + 0.5).powi(2);
        let by = signed(whole(self.radius + 0.5));
        let mut rows = Vec::new();
        for (y, z) in (-by..=by).flat_map(|y| (-by..=by).map(move |z| (y, z))) {
            let left = square - f64::from(y).powi(2) - f64::from(z).powi(2);
            if left >= 0.0 {
                rows.push((y, z, signed(whole(left.sqrt()))));
            }
        }
        for block in self.middle() {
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

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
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
fn whole(number: f64) -> u32 {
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
