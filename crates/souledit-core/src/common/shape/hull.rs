//! Convex hulls of points, as the half-spaces that contain all of them. All tests are exact.

use super::outline::Line;
use super::rows::first_block;
use super::{Region, Shape};
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::BlockSet;

/// Coordinates further out are moved here. No world reaches that far, and the distances from a
/// plane stay in 64 bits within a section.
const EDGE: i32 = 1 << 26;
/// Up to this many sections in its bounds the volume of a hull is exact.
const EXACT_SECTIONS: u64 = 1 << 14;

type Vector = [i64; 3];

/// The blocks whose centres lie in the convex hull of some points or on its surface. If the
/// points span no body, it is the point, line or area they span, one block thick: the nearest
/// blocks, without gaps.
#[derive(Clone, Debug)]
pub struct Hull {
    bounds: BlockBox,
    /// Without those that `bounds` already stands for.
    planes: Vec<Plane>,
    /// For the outline.
    edges: Vec<[Vector; 2]>,
    faces: Vec<[Vector; 3]>,
    volume: Volume,
}

#[derive(Clone, Copy, Debug)]
enum Volume {
    Exact(u64),
    /// Precise only for large bodies.
    About(u64),
}

/// The half-space of all points whose product with `normal` is at most `limit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Plane {
    normal: Vector,
    limit: i128,
}

/// A triangle of the surface; seen from outside its corners go round one way.
#[derive(Clone, Copy, Debug)]
struct Face {
    corners: [Vector; 3],
    plane: Plane,
}

fn minus(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|i| a[i] - b[i])
}

fn cross(a: Vector, b: Vector) -> Vector {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Vector, b: Vector) -> i128 {
    a.iter()
        .zip(b)
        .map(|(&a, b)| i128::from(a) * i128::from(b))
        .sum()
}

/// The greatest common divisor, 0 only for zeros.
fn divisor(vector: Vector) -> i64 {
    vector.iter().fold(0, |mut a, &b| {
        let mut b = b;
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a.abs()
    })
}

fn reduced(vector: Vector) -> Vector {
    let by = divisor(vector).max(1);
    vector.map(|n| n / by)
}

/// The axis along which a vector is longest, and the other two.
fn axes(vector: Vector) -> [usize; 3] {
    let [x, y, z] = vector.map(i64::abs);
    if y >= x && y >= z {
        [1, 2, 0]
    } else if x >= z {
        [0, 1, 2]
    } else {
        [2, 0, 1]
    }
}

impl Plane {
    fn at(normal: Vector, point: Vector) -> Self {
        Self {
            normal,
            limit: dot(normal, point),
        }
    }

    /// Above 0 outside.
    fn distance(&self, point: Vector) -> i128 {
        dot(self.normal, point) - self.limit
    }

    /// Both sides of a layer around the plane through `point` that holds exactly one block of
    /// each line along the longest axis of `normal`.
    fn layer(normal: Vector, point: Vector) -> [Self; 2] {
        let thickness = normal.iter().fold(0, |max, n| n.abs().max(max));
        let [mut above, mut below] =
            [normal, normal.map(|n| -n)].map(|normal| Self::at(normal, point));
        above.limit += i128::from((thickness - 1) / 2);
        below.limit += i128::from(thickness / 2);
        [above, below]
    }

    /// Takes the blocks outside out of the section whose first block has this `distance`.
    fn cut(&self, words: &mut [u64; 64], distance: i64) {
        let [along, up, south] = self.normal;
        let step = along.abs();
        // Counts from the end of the row that lies deepest inside.
        let start = distance + 15 * along.min(0);
        for (y, layer) in (0..).zip(words.as_chunks_mut::<4>().0) {
            for (z, word) in (0..).zip(layer) {
                let mut keep = 0;
                for part in 0..4 {
                    let row = start + up * y + south * (z * 4 + part);
                    let mut inside = 0;
                    for more in [8, 4, 2, 1, 1] {
                        let fits = row + step * (inside + more - 1) <= 0;
                        inside += if fits { more } else { 0 };
                    }
                    let bits = if along < 0 {
                        0xffff_0000_u64 >> inside & 0xffff
                    } else {
                        (1 << inside) - 1
                    };
                    keep |= bits << (part * 16);
                }
                *word &= keep;
            }
        }
    }
}

impl Face {
    fn new(corners: [Vector; 3]) -> Self {
        let [a, b, c] = corners;
        let normal = reduced(cross(minus(b, a), minus(c, a)));
        Self {
            corners,
            plane: Plane::at(normal, a),
        }
    }

    fn edges(&self) -> [[Vector; 2]; 3] {
        let [a, b, c] = self.corners;
        [[a, b], [b, c], [c, a]]
    }
}

impl Hull {
    /// The hull of these points; `None` without any.
    pub fn new(points: &[BlockPos]) -> Option<Self> {
        let point = |pos: &BlockPos| [pos.x, pos.y, pos.z].map(|n| n.clamp(-EDGE, EDGE));
        let near: Vec<[i32; 3]> = points.iter().map(point).collect();
        let bounds = near
            .iter()
            .map(|&[x, y, z]| BlockPos::new(x, y, z))
            .map(|pos| BlockBox::new(pos, pos))
            .reduce(|a, b| a.union(&b))?;
        let mut points: Vec<Vector> = near.iter().map(|point| point.map(i64::from)).collect();
        points.sort_unstable();
        points.dedup();
        let block = Self {
            bounds,
            planes: Vec::new(),
            edges: Vec::new(),
            faces: Vec::new(),
            volume: Volume::Exact(1),
        };
        let start = points[0];
        let Some(&second) = points.get(1) else {
            return Some(block);
        };
        let along = minus(second, start);
        let normal = |&point: &Vector| cross(along, minus(point, start));
        let Some(third) = points.iter().find(|point| normal(point) != [0; 3]) else {
            return Some(block.with_line(&points));
        };
        let plane = Plane::at(reduced(normal(third)), start);
        let Some(&fourth) = points.iter().find(|&&point| plane.distance(point) != 0) else {
            return Some(block.with_area(&points, plane.normal));
        };
        Some(block.with_body(&points, [start, second, *third, fourth]))
    }

    /// The triangles of its surface, between the points it was made of. An area has one side, a line
    /// and a single point have none.
    pub fn faces(&self) -> impl Iterator<Item = [BlockPos; 3]> {
        #[allow(clippy::cast_possible_truncation, reason = "at most 2^26")]
        let block = |[x, y, z]: Vector| BlockPos::new(x as i32, y as i32, z as i32);
        self.faces.iter().map(move |face| face.map(block))
    }

    /// `points` are sorted, so the first and the last are the ends.
    fn with_line(mut self, points: &[Vector]) -> Self {
        let (start, end) = (points[0], points[points.len() - 1]);
        let along = reduced(minus(end, start));
        let [long, others @ ..] = axes(along);
        for other in others {
            let mut normal = [0; 3];
            normal[other] = along[long].abs();
            normal[long] = -along[other] * along[long].signum();
            self.planes.extend(Plane::layer(normal, start));
        }
        self.edges.push([start, end]);
        let steps = (end[long] - start[long]).unsigned_abs();
        self.volume = Volume::Exact(steps + 1);
        self
    }

    /// Looks along the longest axis of the normal: there the area is a polygon, and each of its
    /// columns gets one block.
    fn with_area(mut self, points: &[Vector], normal: Vector) -> Self {
        self.planes.extend(Plane::layer(normal, points[0]));
        let [long, u, v] = axes(normal);
        let turn = |a: Vector, b: Vector, c: Vector| {
            (b[u] - a[u]) * (c[v] - a[v]) - (b[v] - a[v]) * (c[u] - a[u])
        };
        let mut sorted = points.to_vec();
        sorted.sort_unstable_by_key(|point| (point[u], point[v]));
        // One half of the border on the way there, the other on the way back.
        let mut half = |points: &mut dyn Iterator<Item = &Vector>| {
            let mut border: Vec<Vector> = Vec::new();
            for &point in points {
                while let [.., a, b] = border[..]
                    && turn(a, b, point) <= 0
                {
                    border.pop();
                }
                border.push(point);
            }
            self.edges.extend(border.array_windows::<2>().copied());
        };
        half(&mut sorted.iter());
        half(&mut sorted.iter().rev());
        let start = self.edges[0][0];
        let across = self.edges.iter().filter(|edge| !edge.contains(&start));
        self.faces = across.map(|&[a, b]| [start, a, b]).collect();
        let (mut double_area, mut on_border) = (0, 0);
        for &[a, b] in &self.edges {
            let mut side = [0; 3];
            side[u] = b[v] - a[v];
            side[v] = a[u] - b[u];
            debug_assert_eq!(side[long], 0);
            double_area += turn(points[0], a, b);
            on_border += divisor(side);
            self.planes.push(Plane::at(reduced(side), a));
        }
        // Pick's theorem.
        let inside_and_border = i64::midpoint(double_area, on_border) + 1;
        self.volume = Volume::Exact(inside_and_border.unsigned_abs());
        self
    }

    /// Adds the points one by one: the faces that a point sees give way to new ones from their
    /// border to the point.
    fn with_body(mut self, points: &[Vector], [a, b, c, d]: [Vector; 4]) -> Self {
        let mut faces: Vec<Face> = [[a, b, c, d], [a, b, d, c], [a, c, d, b], [b, c, d, a]]
            .into_iter()
            .map(|[a, b, c, behind]| {
                let face = Face::new([a, b, c]);
                if face.plane.distance(behind) > 0 {
                    Face::new([a, c, b])
                } else {
                    face
                }
            })
            .collect();
        for &point in points {
            let mut seen: Vec<[Vector; 2]> = Vec::new();
            faces.retain(|face| {
                let visible = face.plane.distance(point) > 0;
                if visible {
                    seen.extend(face.edges());
                }
                !visible
            });
            seen.sort_unstable();
            let is_border = |&[a, b]: &[Vector; 2]| seen.binary_search(&[b, a]).is_err();
            let border = seen.iter().copied().filter(is_border);
            faces.extend(border.map(|[a, b]| Face::new([a, b, point])));
        }

        self.volume = Volume::About(estimate(&faces));
        self.faces = faces.iter().map(|face| face.corners).collect();
        let mut edges: Vec<_> = faces
            .iter()
            .flat_map(|face| face.edges().map(|edge| (edge, face.plane)))
            .collect();
        edges.sort_unstable();
        // The edge of the neighbour runs the other way; within one flat side none is drawn.
        let is_drawn = |&&([a, b], plane): &&([Vector; 2], Plane)| {
            let behind = edges.binary_search_by_key(&[b, a], |&(edge, _)| edge);
            a < b && behind.is_ok_and(|at| edges[at].1 != plane)
        };
        self.edges = edges
            .iter()
            .filter(is_drawn)
            .map(|&(edge, _)| edge)
            .collect();
        let is_slanted = |plane: &Plane| plane.normal.iter().filter(|&&n| n != 0).count() > 1;
        self.planes = faces.iter().map(|face| face.plane).collect();
        self.planes.retain(is_slanted);
        self.planes.sort_unstable();
        self.planes.dedup();
        self
    }
}

/// The blocks in a large body: its volume, plus half the blocks on its surface, plus one. The
/// error grows only with its length.
fn estimate(faces: &[Face]) -> u64 {
    let origin = faces.first().map_or([0; 3], |face| face.corners[0]);
    let (mut volume, mut surface) = (0_i128, 0_i128);
    for face in faces {
        let [a, b, c] = face.corners;
        let normal = cross(minus(b, a), minus(c, a));
        volume += dot(normal, minus(a, origin));
        surface += i128::from(divisor(normal));
    }
    u64::try_from(volume / 6 + surface / 4 + 1).unwrap_or(u64::MAX)
}

impl Shape for Hull {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        if self.bounds.intersection(&section.bounds()).is_none() {
            return BlockSet::EMPTY;
        }
        let first = first_block(section);
        let nearest = |plane: &Plane| plane.normal.map(|n| 15 * n.min(0)).iter().sum::<i64>();
        let farthest = |plane: &Plane| plane.normal.map(|n| 15 * n.max(0)).iter().sum::<i64>();
        let is_outside = |plane: &Plane| plane.distance(first) + i128::from(nearest(plane)) > 0;
        if self.planes.iter().any(is_outside) {
            return BlockSet::EMPTY;
        }
        let mut words = *self.bounds.blocks_in(section).words();
        for plane in &self.planes {
            let distance = plane.distance(first);
            // A plane that cuts the section is near, so the number is small.
            if distance + i128::from(farthest(plane)) > 0
                && let Ok(distance) = i64::try_from(distance)
            {
                plane.cut(&mut words, distance);
            }
        }
        BlockSet::from_words(words)
    }
}

impl Region for Hull {
    fn volume(&self) -> u64 {
        let estimated = match self.volume {
            Volume::Exact(blocks) => return blocks,
            Volume::About(blocks) => blocks,
        };
        let (low, high) = (self.bounds.min().section(), self.bounds.max().section());
        let touched = BlockBox::new(
            BlockPos::new(low.x, low.y, low.z),
            BlockPos::new(high.x, high.y, high.z),
        );
        if touched.volume() > EXACT_SECTIONS {
            return estimated;
        }
        self.bounds
            .chunks()
            .flat_map(|chunk| self.bounds.section_heights().map(move |y| chunk.section(y)))
            .map(|section| u64::from(self.blocks_in(section).count()))
            .sum()
    }

    fn outline(&self) -> Vec<Line> {
        #[allow(clippy::cast_precision_loss, reason = "at most 2^26")]
        let center = |point: Vector| point.map(|n| n as f64 + 0.5);
        let line = |&[from, to]: &[Vector; 2]| Line {
            from: center(from),
            to: center(to),
        };
        self.edges.iter().map(line).collect()
    }
}
