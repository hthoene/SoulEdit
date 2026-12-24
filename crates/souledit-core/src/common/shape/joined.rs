//! Hulls that join lines and loops of blocks.

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use super::Shape;
use super::path::{around, distance, thickened, whole};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos, SectionPos};
use crate::common::section::BlockSet;

/// A place, counted from the first block of the first outline.
type Place = [f64; 3];

/// Places are as exact as this.
const EXACT: f64 = 1e-6;
/// Blocks along a hull after which its chunks are found anew.
const PIECE: f64 = 32.0;
/// A cross-section with a shorter way around may lie between the middles of all blocks.
const NARROW: f64 = 6.0;
/// The turns of a loop that are compared before the best one is refined.
const TURNS: usize = 128;

/// A line or a loop of blocks, one next to the other, also over edges and corners.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    blocks: Vec<BlockPos>,
    is_loop: bool,
    bounds: BlockBox,
}

impl Outline {
    /// The blocks in their order; in a loop the first one follows the last. `None` without a block.
    pub fn new(blocks: Vec<BlockPos>, is_loop: bool) -> Option<Self> {
        let bounds = around(&blocks)?;
        Some(Self {
            blocks,
            is_loop,
            bounds,
        })
    }

    /// The blocks in their order.
    pub fn blocks(&self) -> &[BlockPos] {
        &self.blocks
    }

    /// Whether it has no ends.
    pub fn is_loop(&self) -> bool {
        self.is_loop
    }

    /// `count` places in even steps along it. If it has to be `closed`, a line goes there and back.
    fn places(&self, origin: BlockPos, count: usize, closed: bool) -> Vec<Place> {
        let mut corners: Vec<Place> = self.blocks.iter().map(|&at| place(at, origin)).collect();
        if self.is_loop {
            corners.extend(corners.first().copied());
        } else if closed {
            corners.extend(corners.clone().into_iter().rev().skip(1));
        }
        let ways = corners.windows(2).map(|pair| distance(pair[0], pair[1]));
        let ways: Vec<f64> = ways.collect();
        let steps = if closed { count } else { count - 1 };
        let step = ways.iter().sum::<f64>() / number(steps.max(1));
        let (mut corner, mut before) = (0, 0.0);
        (0..count)
            .map(|at| {
                let along = step * number(at);
                while corner + 1 < ways.len() && before + ways[corner] < along {
                    before += ways[corner];
                    corner += 1;
                }
                let Some(way) = ways.get(corner) else {
                    return corners[0];
                };
                let share = ((along - before) / way).clamp(0.0, 1.0);
                mix([1.0 - share, share], [corners[corner], corners[corner + 1]])
            })
            .collect()
    }

    /// How long the way along it is.
    fn length(&self, closed: bool) -> f64 {
        let ways = self.blocks.windows(2);
        let ways = ways.map(|pair| distance(place(pair[0], pair[1]), [0.0; 3]));
        let there: f64 = ways.sum();
        let back = match (self.blocks.first(), self.blocks.last()) {
            (Some(&first), Some(&last)) if self.is_loop => distance(place(last, first), [0.0; 3]),
            _ if closed => there,
            _ => 0.0,
        };
        there + back
    }
}

/// A smooth hull through outlines in their order: a surface without gaps, open where it begins and
/// ends. Between lines alone it is a sheet; a line between loops is a flattened loop. Which blocks
/// that are is found out when the first section is asked for.
#[derive(Debug)]
pub struct Joined {
    outlines: Vec<Outline>,
    radius: f64,
    bounds: BlockBox,
    /// The boxes around the pieces along it.
    pieces: Vec<BlockBox>,
    /// How many blocks it has at most, roughly.
    volume: u64,
    sections: OnceLock<HashMap<SectionPos, BlockSet>>,
}

impl Joined {
    /// Joins outlines. `radius` is that of a ball around each block of the surface: 0 is one block.
    /// `None` for fewer than two.
    pub fn new(outlines: Vec<Outline>, radius: f64) -> Option<Self> {
        let [first, _, ..] = &outlines[..] else {
            return None;
        };
        let origin = first.blocks[0];
        let closed = outlines.iter().any(Outline::is_loop);
        let rings: Vec<[Place; 2]> = outlines
            .iter()
            .map(|outline| [outline.bounds.min(), outline.bounds.max()].map(|at| place(at, origin)))
            .collect();
        let grown = whole(radius + 0.5);
        let thick = 2.0 * f64::from(grown);
        let mut pieces = Vec::new();
        let mut volume = 0.0;
        for (at, times) in spans(&rings).into_iter().enumerate() {
            split(bent_box(&rings, at, times), 0, &mut |[low, high]| {
                let corners = [low.map(f64::floor), high.map(f64::ceil)];
                let [low, high] = corners.map(|corner| block(corner, origin));
                pieces.push(BlockBox::new(low, high).grown(grown));
            });
            let around = outlines[at].length(closed);
            let around = around.max(outlines[at + 1].length(closed)) + 1.0;
            // As much again is added at each edge as it is thick.
            volume += (around + thick) * (times[1] * times[1] + 1.0 + thick);
        }
        let first = *pieces.first()?;
        let bounds = pieces.iter().fold(first, |all, piece| all.union(piece));
        Some(Self {
            bounds,
            pieces,
            volume: rounded(volume * (thick + 1.0)),
            outlines,
            radius,
            sections: OnceLock::new(),
        })
    }

    /// How many blocks it has at most, roughly, known before they are found.
    pub fn volume(&self) -> u64 {
        self.volume
    }

    fn find(&self) -> HashMap<SectionPos, BlockSet> {
        let closed = self.outlines.iter().any(Outline::is_loop);
        let longest = self.outlines.iter().map(|outline| outline.length(closed));
        let longest = longest.fold(0.0, f64::max);
        // Two places for each block, so that corners stay corners.
        let count = usize::try_from(whole(longest * 2.0)).unwrap_or(usize::MAX) + 2;
        let origin = self.outlines[0].blocks[0];
        let rings = self.outlines.iter();
        let mut rings: Vec<_> = rings
            .map(|outline| outline.places(origin, count, closed))
            .collect();
        align(&mut rings, closed);

        let mut surface = Surface {
            origin,
            blocks: HashMap::new(),
        };
        for outline in &self.outlines {
            outline.blocks.iter().for_each(|&at| surface.put(at));
        }
        let boxes: Vec<[Place; 2]> = self
            .outlines
            .iter()
            .map(|outline| [outline.bounds.min(), outline.bounds.max()].map(|at| place(at, origin)))
            .collect();
        for (at, times) in spans(&boxes).into_iter().enumerate() {
            let bent: Vec<[Place; 4]> = (0..count)
                .map(|along| {
                    let near = neighbours(rings.len(), at);
                    bend(
                        near.map(|(ring, beyond)| {
                            let own = rings[ring][along];
                            beyond
                                .map_or(own, |mirror| mix([2.0, -1.0], [own, rings[mirror][along]]))
                        }),
                        times,
                    )
                })
                .collect();
            // A curve is nowhere faster than three times its longest side.
            let fastest = bent.iter().flat_map(|sides| {
                let sides = sides.windows(2);
                sides.map(|pair| distance(pair[0], pair[1]))
            });
            let steps = whole(3.0 * fastest.fold(0.0, f64::max)).saturating_add(1);
            let mut before = Vec::new();
            for step in 0..=steps {
                let time = f64::from(step) / f64::from(steps);
                let ring: Vec<Place> = bent.iter().map(|&sides| along(sides, time)).collect();
                surface.strip(&before, &ring, closed);
                before = ring;
            }
        }
        if self.radius < 0.5 {
            return surface.blocks;
        }
        let middle = surface.blocks.iter();
        let middle = middle.flat_map(|(at, set)| set.iter().map(|block| at.block(block)));
        thickened(middle, self.radius)
    }
}

impl Shape for Joined {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let chunks = self.pieces.iter().flat_map(BlockBox::chunks);
        let chunks: BTreeSet<_> = chunks.map(|chunk| (chunk.x, chunk.z)).collect();
        let chunks = chunks.into_iter().map(|(x, z)| ChunkPos::new(x, z));
        Some(chunks.collect())
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let sections = self.sections.get_or_init(|| self.find());
        sections.get(&section).cloned().unwrap_or(BlockSet::EMPTY)
    }
}

/// The blocks of a surface made of triangles.
struct Surface {
    origin: BlockPos,
    blocks: HashMap<SectionPos, BlockSet>,
}

impl Surface {
    fn put(&mut self, at: BlockPos) {
        let set = self.blocks.entry(at.section()).or_insert(BlockSet::EMPTY);
        set.insert(at.index());
    }

    /// The part between two neighbouring cross-sections.
    fn strip(&mut self, before: &[Place], ring: &[Place], closed: bool) {
        let next = |at: usize| (at + 1) % ring.len();
        let last = ring.len() - usize::from(!closed);
        let around: f64 = (0..last).map(|at| distance(ring[at], ring[next(at)])).sum();
        if around < NARROW {
            for &at in ring {
                self.put(block(at.map(|n| (n + 0.5 - EXACT).floor()), self.origin));
            }
        }
        if before.is_empty() {
            return;
        }
        for at in 0..last {
            let (a, b) = (before[at], before[next(at)]);
            let (c, d) = (ring[at], ring[next(at)]);
            self.triangle([a, b, c]);
            self.triangle([b, d, c]);
        }
    }

    /// Of each line through the middles of blocks along an axis that meets the triangle, the block
    /// where it does. So no way from side to side of blocks leads through the surface.
    fn triangle(&mut self, corners: [Place; 3]) {
        let low: Place = std::array::from_fn(|axis| {
            let least = corners
                .iter()
                .fold(f64::INFINITY, |all, at| all.min(at[axis]));
            (least - EXACT).ceil()
        });
        let high: Place = std::array::from_fn(|axis| {
            let most = corners
                .iter()
                .fold(f64::NEG_INFINITY, |all, at| all.max(at[axis]));
            (most + EXACT).floor()
        });
        for axis in 0..3 {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            if low[u] > high[u] || low[v] > high[v] {
                continue;
            }
            let side = |from: Place, to: Place, at: [f64; 2]| {
                (to[u] - from[u]) * (at[1] - from[v]) - (to[v] - from[v]) * (at[0] - from[u])
            };
            let [a, b, c] = corners;
            let area = side(a, b, [c[u], c[v]]);
            if area.abs() < EXACT * EXACT {
                continue;
            }
            let mut at = [low[u], low[v]];
            while at[0] <= high[u] {
                at[1] = low[v];
                while at[1] <= high[v] {
                    let shares = [side(b, c, at), side(c, a, at), side(a, b, at)];
                    let shares = shares.map(|share| share / area);
                    if shares.iter().all(|&share| share >= -EXACT) {
                        let met = mix(shares, corners)[axis];
                        let mut place = [0.0; 3];
                        place[axis] = (met + 0.5 - EXACT).floor();
                        (place[u], place[v]) = (at[0], at[1]);
                        self.put(block(place, self.origin));
                    }
                    at[1] += 1.0;
                }
                at[0] += 1.0;
            }
        }
    }
}

/// Turns each cross-section so that the way to the one before is not twisted.
fn align(rings: &mut [Vec<Place>], closed: bool) {
    let mut known: Option<usize> = None;
    for own in 0..rings.len() {
        let middle = middle(&rings[own]);
        let spread = rings[own].iter().map(|&at| distance(at, middle));
        if spread.fold(0.0, f64::max) < 0.5 {
            // A single block fits as it is.
            continue;
        }
        if let Some(before) = known {
            let (left, right) = rings.split_at_mut(own);
            fit(&left[before], &mut right[0], closed);
        }
        known = Some(own);
    }
}

/// Turns the places of `ring`, and turns them around, so that they lie as those of `before` do.
fn fit(before: &[Place], ring: &mut [Place], closed: bool) {
    let count = ring.len();
    let (from, to) = (middle(before), middle(ring));
    let old: Vec<Place> = before.iter().map(|&at| minus(at, from)).collect();
    let new: Vec<Place> = ring.iter().map(|&at| minus(at, to)).collect();
    // How well they fit, seen at some of the places.
    let sparse = (count / 512).max(1);
    let fits = |old: &[Place], is_reversed: bool, turn: usize| -> f64 {
        let some = (0..count).step_by(sparse);
        some.map(|at| dot(old[at], new[turned(at, is_reversed, turn, count)]))
            .sum()
    };
    let (faces, other) = (normal(&old, closed), normal(&new, closed));
    let (is_reversed, old) = match (faces, other) {
        (Some(faces), Some(other)) => {
            // Both have to go around the way from one to the other in the same direction. Where that
            // way does not tell, the smaller angle between them decides.
            let way = unit(minus(to, from)).unwrap_or([0.0; 3]);
            let same = dot(faces, other) + 4.0 * dot(faces, way) * dot(other, way);
            let other = if same < 0.0 { other.map(|n| -n) } else { other };
            let tilted = old.iter().map(|&at| tilt(at, faces, other)).collect();
            (Some(same < 0.0), tilted)
        }
        _ => (None, old),
    };
    let mut best = (f64::NEG_INFINITY, false, 0);
    let mut take = |is_reversed: bool, turn: usize| {
        let fit = fits(&old, is_reversed, turn);
        if fit > best.0 + EXACT {
            best = (fit, is_reversed, turn);
        }
        best
    };
    let coarse = if closed {
        (count / TURNS).max(1)
    } else {
        count
    };
    for direction in [false, true] {
        if is_reversed.is_none_or(|known| known == direction) {
            for turn in (0..count).step_by(coarse) {
                take(direction, turn);
            }
        }
    }
    if closed {
        let (_, direction, about) = take(false, 0);
        for turn in 0..2 * coarse {
            take(direction, (about + count - coarse % count + turn) % count);
        }
    }
    let (_, is_reversed, turn) = best;
    let old = ring.to_vec();
    for (at, place) in ring.iter_mut().enumerate() {
        *place = old[turned(at, is_reversed, turn, count)];
    }
}

/// The place that comes to stand at `at`.
fn turned(at: usize, is_reversed: bool, turn: usize, count: usize) -> usize {
    let at = if is_reversed { count - 1 - at } else { at };
    (at + turn) % count
}

/// The direction a loop faces, `None` if it has no area.
fn normal(places: &[Place], closed: bool) -> Option<Place> {
    let next = places.iter().cycle().skip(1);
    let parts = places.iter().zip(next).map(|(&a, &b)| cross(a, b));
    let sum = parts.fold([0.0; 3], |all, part| mix([1.0, 1.0], [all, part]));
    unit(sum).filter(|_| closed && dot(sum, sum) > 1.0)
}

/// Turns a place as the shortest turn does that takes the direction `from` to `to`.
fn tilt(at: Place, from: Place, to: Place) -> Place {
    let axis = cross(from, to);
    let (once, cosine) = (cross(axis, at), dot(from, to));
    let twice = cross(axis, once);
    mix([1.0, 1.0, 1.0 / (1.0 + cosine).max(0.1)], [at, once, twice])
}

/// Of each pair of neighbouring outlines how long the curve takes for the part before it, for its
/// own and for the one after it: the roots of the distances (centripetal Catmull-Rom). From the
/// boxes around the outlines.
fn spans(rings: &[[Place; 2]]) -> Vec<[f64; 3]> {
    let times = rings.windows(2).map(|pair| {
        let [low, high] = [0, 1].map(|end| distance(pair[0][end], pair[1][end]));
        low.max(high).max(1.0).sqrt()
    });
    let times: Vec<f64> = times.collect();
    let near = |at: usize| {
        let before = at.checked_sub(1).map_or(times[at], |at| times[at]);
        [before, times[at], *times.get(at + 1).unwrap_or(&times[at])]
    };
    (0..times.len()).map(near).collect()
}

/// The outlines a part of the curve depends on: the one before it, its two ends and the one after.
/// Beyond the first and the last it goes on as it came: such a place is mirrored, and the second
/// number says which one is.
fn neighbours(count: usize, at: usize) -> [(usize, Option<usize>); 4] {
    let before = at
        .checked_sub(1)
        .map_or((at, Some(at + 1)), |at| (at, None));
    let after = if at + 2 < count {
        (at + 2, None)
    } else {
        (at + 1, Some(at))
    };
    [before, (at, None), (at + 1, None), after]
}

/// How much the place before, the own one and the next one count for the point that draws the curve
/// out of a place (as a cubic Bézier curve).
fn pull(before: f64, own: f64) -> [f64; 3] {
    let (short, long) = (own / before, own / (before + own));
    [
        (long - short) / 3.0,
        1.0 + (short - 1.0) / 3.0,
        (1.0 - long) / 3.0,
    ]
}

/// The Bézier curve between the second and the third of four places.
fn bend([before, start, end, after]: [Place; 4], [came, own, goes]: [f64; 3]) -> [Place; 4] {
    [
        start,
        mix(pull(came, own), [before, start, end]),
        mix(pull(goes, own), [after, end, start]),
        end,
    ]
}

/// The same for boxes: each place of the curve lies within the box that comes of these.
fn bent_box(rings: &[[Place; 2]], at: usize, [came, own, goes]: [f64; 3]) -> [[Place; 2]; 4] {
    let near = neighbours(rings.len(), at).map(|(ring, mirror)| match mirror {
        Some(mirror) => mix_boxes([2.0, -1.0], [rings[ring], rings[mirror]]),
        None => rings[ring],
    });
    let [before, start, end, after] = near;
    [
        start,
        mix_boxes(pull(came, own), [before, start, end]),
        mix_boxes(pull(goes, own), [after, end, start]),
        end,
    ]
}

/// Halves a curve of boxes until its parts are short, and hands on the box around each.
fn split(boxes: [[Place; 2]; 4], depth: u32, found: &mut impl FnMut([Place; 2])) {
    let [a, b, c, d] = boxes;
    let far = [b, c, d].into_iter().flat_map(|other| {
        let ends = [0, 1].map(|end| distance(a[end], other[end]));
        ends.into_iter()
    });
    if depth >= 10 || far.fold(0.0, f64::max) <= PIECE {
        let low = std::array::from_fn(|axis| {
            let all = boxes.iter().map(|[low, _]| low[axis]);
            all.fold(f64::INFINITY, f64::min)
        });
        let high = std::array::from_fn(|axis| {
            let all = boxes.iter().map(|[_, high]| high[axis]);
            all.fold(f64::NEG_INFINITY, f64::max)
        });
        found([low, high]);
        return;
    }
    let half = |a, b| mix_boxes([0.5, 0.5], [a, b]);
    let (ab, bc, cd) = (half(a, b), half(b, c), half(c, d));
    let (abc, bcd) = (half(ab, bc), half(bc, cd));
    let middle = half(abc, bcd);
    split([a, ab, abc, middle], depth + 1, found);
    split([middle, bcd, cd, d], depth + 1, found);
}

/// The place of a Bézier curve at a time from 0 to 1.
fn along(sides: [Place; 4], time: f64) -> Place {
    let left = 1.0 - time;
    let shares = [
        left * left * left,
        3.0 * left * left * time,
        3.0 * left * time * time,
        time * time * time,
    ];
    mix(shares, sides)
}

fn mix<const N: usize>(shares: [f64; N], places: [Place; N]) -> Place {
    std::array::from_fn(|axis| (0..N).map(|at| shares[at] * places[at][axis]).sum())
}

/// The box around all that [`mix`] makes of places in these boxes.
fn mix_boxes<const N: usize>(shares: [f64; N], boxes: [[Place; 2]; N]) -> [Place; 2] {
    let end = |end: usize| {
        let places = std::array::from_fn(|at| {
            let turned = if shares[at] < 0.0 { 1 - end } else { end };
            boxes[at][turned]
        });
        mix(shares, places)
    };
    [end(0), end(1)]
}

fn middle(places: &[Place]) -> Place {
    let sum = places
        .iter()
        .fold([0.0; 3], |all, &at| mix([1.0, 1.0], [all, at]));
    sum.map(|n| n / number(places.len()))
}

fn minus(a: Place, b: Place) -> Place {
    mix([1.0, -1.0], [a, b])
}

fn dot(a: Place, b: Place) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn cross(a: Place, b: Place) -> Place {
    std::array::from_fn(|axis| {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        a[u] * b[v] - a[v] * b[u]
    })
}

fn unit(way: Place) -> Option<Place> {
    let length = dot(way, way).sqrt();
    (length > EXACT).then(|| way.map(|n| n / length))
}

fn place(at: BlockPos, origin: BlockPos) -> Place {
    [(at.x, origin.x), (at.y, origin.y), (at.z, origin.z)]
        .map(|(at, origin)| f64::from(at) - f64::from(origin))
}

/// The block at whole numbers.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a cast to a smaller number stops at its limits"
)]
fn block(at: Place, origin: BlockPos) -> BlockPos {
    origin.offset(at.map(|n| n as i32))
}

#[allow(clippy::cast_precision_loss, reason = "no outline has 2^52 places")]
fn number(count: usize) -> f64 {
    count as f64
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast to a smaller number stops at its limits"
)]
fn rounded(number: f64) -> u64 {
    number as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// A thin circle, seen from the side `flat` turns the plane x, z to.
    fn circle(radius: i32, flat: impl Fn(i32, i32) -> [i32; 3]) -> Vec<BlockPos> {
        let mut blocks: Vec<BlockPos> = Vec::new();
        for step in 0..radius * 40 {
            let angle = f64::from(step) / f64::from(radius * 40) * std::f64::consts::TAU;
            let at = [angle.cos(), angle.sin()].map(|n| whole(n.abs() * f64::from(radius) + 0.5));
            let [x, z] = at.map(|n| i32::try_from(n).unwrap());
            let x = if angle.cos() < 0.0 { -x } else { x };
            let z = if angle.sin() < 0.0 { -z } else { z };
            let [x, y, z] = flat(x, z);
            let at = BlockPos::new(x, y, z);
            if !blocks.contains(&at) {
                blocks.push(at);
            }
        }
        blocks
    }

    fn joined(outlines: &[(&[BlockPos], bool)], radius: f64) -> HashSet<[i32; 3]> {
        let outlines = outlines.iter();
        let outlines = outlines.map(|&(blocks, is_loop)| Outline::new(blocks.to_vec(), is_loop));
        let shape = Joined::new(outlines.collect::<Option<_>>().unwrap(), radius).unwrap();
        let chunks = shape.chunks().unwrap();
        let sections = shape.sections.get_or_init(|| shape.find());
        let mut blocks = HashSet::new();
        for (at, set) in sections {
            assert!(chunks.contains(&at.chunk()));
            for block in set.iter().map(|block| at.block(block)) {
                assert!(shape.bounds().contains(block), "{block:?}");
                blocks.insert([block.x, block.y, block.z]);
            }
        }
        let volume = shape.volume();
        assert!(volume >= blocks.len() as u64, "{volume} {}", blocks.len());
        blocks
    }

    fn length(x: i32, z: i32) -> f64 {
        f64::from(x).hypot(f64::from(z))
    }

    #[test]
    fn two_circles_give_a_closed_tube() {
        let (wide, narrow) = (
            circle(9, |x, z| [x, 0, z]),
            circle(4, |x, z| [x + 3, 20, z]),
        );
        let mut others = Vec::new();
        for turn in [0, 5, 13] {
            for is_reversed in [false, true] {
                let mut other = narrow.clone();
                other.rotate_left(turn);
                if is_reversed {
                    other.reverse();
                }
                others.push(other);
            }
        }
        for other in others {
            for pair in [[&wide, &other], [&other, &wide]] {
                let tube = joined(&pair.map(|blocks| (&blocks[..], true)), 0.0);
                for y in 0..=20 {
                    // It is as wide as it should be there, and round.
                    let share = f64::from(y) / 20.0;
                    let (radius, middle) = (9.0 - 5.0 * share, 3.0 * share);
                    for &[x, _, z] in tube.iter().filter(|at| at[1] == y) {
                        let away = (f64::from(x) - middle).hypot(f64::from(z));
                        assert!((away - radius).abs() < 1.2, "{x} {y} {z}: {away} {radius}");
                    }
                }
                // Nothing leads out of it except at its ends.
                let (mut next, mut seen) = (vec![[1, 10, 0]], HashSet::new());
                while let Some(at @ [x, y, z]) = next.pop() {
                    if !(0..=20).contains(&y) || tube.contains(&at) || !seen.insert(at) {
                        continue;
                    }
                    assert!(length(x, z) < 12.0, "a gap");
                    next.extend([[x - 1, y, z], [x + 1, y, z], [x, y - 1, z]]);
                    next.extend([[x, y + 1, z], [x, y, z - 1], [x, y, z + 1]]);
                }
            }
        }
    }

    #[test]
    fn equal_outlines_give_an_even_tube() {
        let square: Vec<BlockPos> = [[0, 0], [4, 0], [4, 4], [0, 4], [0, 0]]
            .windows(2)
            .flat_map(|side| {
                let [from, to] = [side[0], side[1]];
                let step = [(to[0] - from[0]) / 4, (to[1] - from[1]) / 4];
                (0..4).map(move |n| BlockPos::new(from[0] + step[0] * n, 0, from[1] + step[1] * n))
            })
            .collect();
        for outline in [circle(6, |x, z| [x, 0, z]), square] {
            let mut above: Vec<_> = outline.iter().map(|at| at.offset([0, 9, 0])).collect();
            above.rotate_left(7);
            above.reverse();
            let tube = joined(&[(&outline, true), (&above, true)], 0.0);
            let expected = (0..=9).flat_map(|y| outline.iter().map(move |at| [at.x, y, at.z]));
            assert_eq!(tube, expected.collect());
        }
    }

    #[test]
    fn a_tube_bends_without_being_pinched() {
        let first = circle(5, |x, z| [x, 0, z]);
        let mut last = circle(5, |y, z| [20, 20 + y, z]);
        for _ in 0..2 {
            last.reverse();
            let tube = joined(&[(&first, true), (&last, true)], 0.0);
            // Half way it is still as wide across as at its ends.
            let across = tube.iter().filter(|at| (at[0] + at[1] - 20).abs() <= 1);
            let (mut low, mut high) = ([i32::MAX; 2], [i32::MIN; 2]);
            for &[x, y, z] in across {
                low = [low[0].min(z), low[1].min(x - y)];
                high = [high[0].max(z), high[1].max(x - y)];
            }
            assert_eq!((low[0], high[0]), (-5, 5));
            assert!(high[1] - low[1] >= 9, "{low:?} {high:?}");
        }
    }

    #[test]
    fn lines_give_a_sheet_and_a_block_gives_a_tip() {
        let line: Vec<_> = (0..=8).map(|x| BlockPos::new(x, 0, 0)).collect();
        let mut above: Vec<_> = line.iter().map(|at| at.offset([0, 5, 0])).collect();
        above.reverse();
        let sheet = joined(&[(&line, false), (&above, false)], 0.0);
        let expected: HashSet<_> = (0..=8)
            .flat_map(|x| (0..=5).map(move |y| [x, y, 0]))
            .collect();
        assert_eq!(sheet, expected);
        assert!(joined(&[(&line, false), (&above, false)], 1.0).contains(&[4, 2, 1]));

        let tip = [BlockPos::new(0, 30, 0)];
        let cone = joined(&[(&circle(5, |x, z| [x, 0, z]), true), (&tip, false)], 0.0);
        for y in 0..=30 {
            assert!(cone.iter().any(|at| at[1] == y), "{y}");
        }
        let mixed = joined(
            &[(&circle(5, |x, z| [x, 20, z]), true), (&line, false)],
            0.0,
        );
        assert!(!mixed.contains(&[2, 10, 0]) && mixed.contains(&[4, 0, 0]));
        assert!(Joined::new(vec![], 0.0).is_none());
    }
}
