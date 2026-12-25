//! Each shape against a slow version block by block, and the rules of each kind of selection.

use std::sync::Arc;

use super::*;
use crate::common::pos::{BlockIndex, BlockPos};
use crate::common::testing::Rng;

const SEEDS: std::ops::Range<u64> = 0..40;

fn at(x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos::new(x, y, z)
}

fn area(a: [i32; 3], b: [i32; 3]) -> BlockBox {
    BlockBox::new(at(a[0], a[1], a[2]), at(b[0], b[1], b[2]))
}

/// A number from `low` to `high`.
fn within(rng: &mut Rng, low: i32, high: i32) -> i32 {
    low + i32::try_from(rng.below(high.abs_diff(low) + 1)).unwrap()
}

fn point(rng: &mut Rng, reach: i32) -> BlockPos {
    let mut next = || within(rng, -reach, reach);
    at(next() - 5, next() * 2 / 3 + 7, next() + 3)
}

/// Compares every block in and around the bounds, and the volume.
fn compare(shape: &dyn Region, seed: u64, expected: impl Fn(BlockPos) -> bool) {
    let around = shape.bounds().grown(1);
    let mut count = 0;
    let mut touched: Option<BlockBox> = None;
    for chunk in around.chunks() {
        for y in around.section_heights() {
            let section = chunk.section(y);
            let blocks = shape.blocks_in(section);
            count += u64::from(blocks.count());
            for i in BlockIndex::all() {
                let pos = section.block(i);
                assert_eq!(
                    blocks.contains(i),
                    expected(pos),
                    "seed {seed}, {pos:?} of {shape:?}"
                );
                if blocks.contains(i) {
                    let block = BlockBox::new(pos, pos);
                    touched = Some(touched.map_or(block, |area| area.union(&block)));
                }
            }
        }
    }
    assert_eq!(shape.volume(), count, "seed {seed}, volume of {shape:?}");
    let touched = touched.unwrap();
    assert_eq!(
        shape.bounds().union(&touched),
        shape.bounds(),
        "seed {seed}"
    );
}

/// The ellipse test for a box, in whole numbers: `axes` are the ones that count.
fn in_ellipse(area: &BlockBox, pos: BlockPos, axes: [bool; 3]) -> bool {
    let (min, max) = (area.min(), area.max());
    let all = [
        (pos.x, min.x, max.x),
        (pos.y, min.y, max.y),
        (pos.z, min.z, max.z),
    ];
    let used: Vec<(i128, i128)> = all
        .into_iter()
        .zip(axes)
        .filter(|(_, used)| *used)
        .map(|((at, low, high), _)| {
            let distance = i128::from(2 * at - low - high);
            (distance * distance, i128::from(high - low + 1).pow(2))
        })
        .collect();
    let product: i128 = used.iter().map(|(_, size)| size).product();
    used.iter()
        .map(|(distance, size)| distance * (product / size))
        .sum::<i128>()
        <= product
}

#[test]
fn boxes_equal_the_slow_version() {
    let mut rng = Rng::new(1);
    for seed in 0..10 {
        let area = BlockBox::new(point(&mut rng, 25), point(&mut rng, 25));
        compare(&area, seed, |pos| area.contains(pos));
    }
}

#[test]
fn round_shapes_equal_the_slow_version() {
    for seed in SEEDS {
        let mut rng = Rng::new(seed);
        let area = BlockBox::new(point(&mut rng, 13), point(&mut rng, 13));
        let ellipsoid = Ellipsoid::inside(&area);
        assert_eq!(ellipsoid.bounds(), area);
        compare(&ellipsoid, seed, |pos| in_ellipse(&area, pos, [true; 3]));
        let cylinder = Cylinder::inside(&area);
        assert_eq!(cylinder.bounds(), area);
        compare(&cylinder, seed, |pos| {
            let heights = area.min().y..=area.max().y;
            heights.contains(&pos.y) && in_ellipse(&area, pos, [true, false, true])
        });
    }
}

#[test]
fn radii_count_from_the_centre_of_a_block() {
    let center = at(-3, 70, 16);
    let one = Ellipsoid::new(center, [0.0, f64::NAN, -4.0]);
    assert_eq!(
        (one.volume(), one.bounds()),
        (1, BlockBox::new(center, center))
    );
    let whole = Ellipsoid::new(center, [5.0; 3]);
    let same = Ellipsoid::inside(&BlockBox::new(center, center).grown(5));
    compare(&whole, 0, |pos| {
        same.blocks_in(pos.section()).contains(pos.index())
    });
    // With half blocks some lie exactly on the edge: 3² + 4² = 5², and in scaled form.
    let holds = |shape: &dyn Shape, offset| {
        let pos = center.offset(offset);
        shape.blocks_in(pos.section()).contains(pos.index())
    };
    let sphere = Ellipsoid::new(center, [4.5; 3]);
    assert!(holds(&sphere, [3, 4, 0]) && holds(&sphere, [0, 0, -5]));
    assert!(!holds(&sphere, [3, 4, 1]) && !holds(&sphere, [6, 0, 0]));
    for (long, by) in [(14.5, 3), (24.5, 5), (34.5, 7), (54.5, 11)] {
        let ellipsoid = Ellipsoid::new(center, [4.5, long, 4.5]);
        assert!(holds(&ellipsoid, [3, 4 * by, 0]) && holds(&ellipsoid, [0, -3 * by, 4]));
        let cylinder = Cylinder::new(center, [4.5, long], 60);
        assert!(holds(&cylinder, [3, -10, 4 * by]) && !holds(&cylinder, [3, 1, 0]));
    }
}

/// Whether the centre of a column lies on an edge or inside an odd number of loops.
fn in_polygon(corners: &[[i32; 2]], x: i32, z: i32) -> bool {
    let mut inside = false;
    for (i, a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % corners.len()];
        let [ax, az, bx, bz] = [a[0] - x, a[1] - z, b[0] - x, b[1] - z].map(i64::from);
        let turn = ax * bz - bx * az;
        if turn == 0 && ax * bx + az * bz <= 0 {
            return true;
        }
        // Looks towards higher x.
        if (az > 0) != (bz > 0) && (turn > 0) == (bz > az) {
            inside = !inside;
        }
    }
    inside
}

#[test]
fn polygons_equal_the_slow_version() {
    for seed in SEEDS {
        let mut rng = Rng::new(seed);
        // Few different numbers give edges along the axes, repeated corners and corners on edges.
        let grid = if seed % 2 == 0 { 1 } else { 9 };
        let corners: Vec<_> = (0..3 + seed % 7)
            .map(|_| [0; 2].map(|_: i32| within(&mut rng, -20, 20) / grid * grid - 4))
            .collect();
        let heights = [within(&mut rng, -9, 20), within(&mut rng, -9, 20)];
        let polygon = Polygon::new(&corners, heights).unwrap();
        compare(&polygon, seed, |pos| {
            let (low, high) = (heights[0].min(heights[1]), heights[0].max(heights[1]));
            (low..=high).contains(&pos.y) && in_polygon(&corners, pos.x, pos.z)
        });
    }
}

type Vector = [i64; 3];

fn vector(pos: BlockPos) -> Vector {
    [pos.x, pos.y, pos.z].map(i64::from)
}

fn normal([a, b, c]: [Vector; 3]) -> Vector {
    let [u, v] = [b, c].map(|p| std::array::from_fn::<_, 3, _>(|i| p[i] - a[i]));
    std::array::from_fn(|i| u[(i + 1) % 3] * v[(i + 2) % 3] - u[(i + 2) % 3] * v[(i + 1) % 3])
}

/// Every plane through three points with all others on one side, as normal and limit.
fn sides(points: &[Vector]) -> Vec<(Vector, i64)> {
    let dot = |a: Vector, b: Vector| (0..3).map(|i| a[i] * b[i]).sum::<i64>();
    let mut sides = Vec::new();
    for &a in points {
        for &b in points {
            for &c in points {
                let normal = normal([a, b, c]);
                let limit = dot(normal, a);
                if normal != [0; 3] && points.iter().all(|&p| dot(normal, p) <= limit) {
                    sides.push((normal, limit));
                }
            }
        }
    }
    sides
}

#[test]
fn hulls_equal_the_slow_version() {
    for seed in SEEDS {
        let mut rng = Rng::new(seed);
        let grid = if seed % 2 == 0 { 1 } else { 6 };
        let mut points: Vec<_> = (0..4 + seed % 6)
            .map(|_| {
                let pos = point(&mut rng, 13);
                at(
                    pos.x / grid * grid,
                    pos.y / grid * grid,
                    pos.z / grid * grid,
                )
            })
            .collect();
        let vectors: Vec<_> = points.iter().map(|&pos| vector(pos)).collect();
        let planes = sides(&vectors);
        let is_flat = planes
            .iter()
            .any(|(n, limit)| planes.contains(&(n.map(|n| -n), -limit)));
        if planes.is_empty() || is_flat {
            continue;
        }
        let hull = Hull::new(&points).unwrap();
        compare(&hull, seed, |pos| {
            let pos = vector(pos);
            let inside = |(n, limit): &(Vector, i64)| {
                n[0] * pos[0] + n[1] * pos[1] + n[2] * pos[2] <= *limit
            };
            planes.iter().all(inside)
        });
        // The order of the points and points inside change nothing.
        points.reverse();
        let corner = points[0].section();
        points.extend(
            hull.blocks_in(corner)
                .iter()
                .step_by(9)
                .map(|i| corner.block(i)),
        );
        assert_eq!(Hull::new(&points).unwrap().volume(), hull.volume());
    }
}

#[test]
fn hulls_without_a_body_are_one_block_thick() {
    let one = Hull::new(&[at(3, -4, 5); 3]).unwrap();
    compare(&one, 0, |pos| pos == at(3, -4, 5));
    assert_eq!(Hull::new(&[]).map(|hull| hull.volume()), None);

    for seed in SEEDS {
        let mut rng = Rng::new(seed);
        let (a, b, c) = (
            point(&mut rng, 13),
            point(&mut rng, 13),
            point(&mut rng, 13),
        );
        let [va, vb, vc] = [a, b, c].map(vector);
        let along: Vector = std::array::from_fn(|i| vb[i] - va[i]);
        let long = (0..3).max_by_key(|&i| along[i].abs()).unwrap();
        // Each step along the longest axis has its nearest block.
        let line = Hull::new(&[a, b]).unwrap();
        let steps = along[long].unsigned_abs() + 1;
        assert_eq!(line.volume(), steps, "seed {seed}");
        let near_line = |pos: Vector| {
            let t = pos[long] - va[long];
            let miss = |i: usize| (along[long] * (pos[i] - va[i]) - along[i] * t).abs() * 2;
            (0..3).all(|i| miss(i) <= along[long].abs())
        };
        check_thin(&line, steps, seed, |pos| near_line(vector(pos)));

        // Each column along the longest axis of the normal has the nearest block.
        let normal = normal([va, vb, vc]);
        let thick = normal.iter().map(|n| n.abs()).max().unwrap();
        let up = (0..3).find(|&i| normal[i].abs() == thick).unwrap();
        if thick == 0 {
            continue;
        }
        let corners = [va, vb, vc]
            .map(|p| [(up + 1) % 3, (up + 2) % 3].map(|i| i32::try_from(p[i]).unwrap()));
        let columns = Polygon::new(&corners, [0, 0]).unwrap().volume();
        let triangle = Hull::new(&[a, b, c, a]).unwrap();
        check_thin(&triangle, columns, seed, |pos| {
            let pos = vector(pos);
            let miss: i64 = (0..3).map(|i| normal[i] * (pos[i] - va[i])).sum();
            miss.abs() * 2 <= thick
        });
    }
}

/// The volume, and that each block is near.
fn check_thin(hull: &Hull, volume: u64, seed: u64, is_near: impl Fn(BlockPos) -> bool) {
    let area = hull.bounds();
    let mut count = 0;
    for chunk in area.chunks() {
        for y in area.section_heights() {
            let section = chunk.section(y);
            for i in hull.blocks_in(section).iter() {
                assert!(is_near(section.block(i)), "seed {seed}, {hull:?}");
                count += 1;
            }
        }
    }
    assert_eq!(
        (count, hull.volume()),
        (volume, volume),
        "seed {seed}, {hull:?}"
    );
}

#[test]
fn a_hull_draws_no_lines_within_a_flat_side() {
    let corners =
        [0, 1, 2, 3, 4, 5, 6, 7].map(|n| at(n & 1, n >> 1 & 1, n >> 2).offset([(n & 1) * 9, 0, 0]));
    let hull = Hull::new(&corners).unwrap();
    assert_eq!((hull.outline().len(), hull.volume()), (12, 11 * 2 * 2));
}

#[test]
fn found_blocks_equal_what_was_added() {
    let mut rng = Rng::new(5);
    let sections = [(-1, -4, 0), (0, -4, 0), (3, 19, -2)].map(|(x, y, z)| SectionPos::new(x, y, z));
    let mut parts: Vec<(SectionPos, BlockSet)> = Vec::new();
    for section in sections {
        for _ in 0..3 {
            let few = BlockIndex::all().filter(|_| rng.below(900) == 0);
            parts.push((section, few.collect()));
        }
    }
    parts.push((sections[1], BlockSet::FULL));
    parts.push((SectionPos::new(90, 0, 0), BlockSet::EMPTY));
    let found = FoundBlocks::new(parts.clone()).unwrap();
    compare(&found, 5, |pos| {
        let here = |(section, set): &(SectionPos, BlockSet)| {
            *section == pos.section() && set.contains(pos.index())
        };
        parts.iter().any(here)
    });
    let (some, rest) = parts.split_at(4);
    let mut joined = FoundBlocks::new(some.to_vec()).unwrap();
    joined.unite(&FoundBlocks::new(rest.to_vec()).unwrap());
    assert_eq!(joined, found);
    assert_eq!(FoundBlocks::new([(sections[0], BlockSet::EMPTY)]), None);
    let corner = BlockSet::from_iter([BlockIndex::at(15, 0, 7)]);
    let corner = FoundBlocks::new([(sections[0], corner)]).unwrap();
    assert_eq!(corner.bounds(), area([-1, -64, 7], [-1, -64, 7]));
}

#[test]
fn the_largest_shapes_neither_overflow_nor_take_long() {
    let (low, high) = (i32::MIN, i32::MAX);
    let all = area([low; 3], [high; 3]);
    let corners = [[low, low], [high, low], [high, high], [low, high]];
    let points: Vec<_> = (0..8)
        .map(|n| [n & 1, n >> 1 & 1, n >> 2].map(|bit| if bit == 1 { high } else { low }))
        .map(|[x, y, z]| at(x, y, z))
        .collect();
    let shapes: [Box<dyn Region>; 8] = [
        Box::new(all),
        Box::new(Ellipsoid::inside(&all)),
        Box::new(Ellipsoid::new(at(high, low, 0), [f64::INFINITY; 3])),
        Box::new(Cylinder::inside(&all)),
        Box::new(Polygon::new(&corners, [low, high]).unwrap()),
        Box::new(Hull::new(&points).unwrap()),
        Box::new(Hull::new(&[points[0], points[7], points[3], points[5]]).unwrap()),
        Box::new(Hull::new(&[points[0], points[7]]).unwrap()),
    ];
    for shape in &shapes {
        assert!(shape.volume() > 1 << 26, "{shape:?}");
        assert!(shape.exceeds(50_000_000) && !shape.outline().is_empty());
        assert!(shape.outline().len() < 400);
        for section in [at(low, low, low), at(0, 0, 0), at(high, high, high)] {
            shape.blocks_in(section.section());
        }
    }
    let middle = SectionPos::new(0, 0, 0);
    assert!(
        shapes[..6]
            .iter()
            .all(|shape| shape.blocks_in(middle).is_full())
    );
}

#[test]
fn estimates_of_huge_shapes_are_close() {
    let close = |shape: &dyn Region, expected: f64| {
        #[allow(clippy::cast_precision_loss, reason = "compared roughly")]
        let volume = shape.volume() as f64;
        assert!(
            (volume / expected - 1.0).abs() < 1e-4,
            "{shape:?}: {volume}, not {expected}"
        );
    };
    let pi = std::f64::consts::PI;
    let radius = |r: i32| f64::from(r) + 0.5;
    let sphere = BlockBox::new(at(0, 0, 0), at(0, 0, 0)).grown(3000);
    close(
        &Ellipsoid::inside(&sphere),
        4.0 / 3.0 * pi * radius(3000).powi(3),
    );
    let disc = area([-90_000, 5, -90_000], [90_000, 5, 90_000]);
    close(&Ellipsoid::inside(&disc), pi * radius(90_000).powi(2));
    close(&Cylinder::inside(&disc), pi * radius(90_000).powi(2));
    let bow = [[0, 0], [40_000, 40_000], [40_000, 0], [0, 40_000]];
    close(
        &Polygon::new(&bow, [1, 2]).unwrap(),
        2.0 * 40_000.0 * 20_000.0,
    );
    // A slanted slab with thin sides, whose surface counts as much as its volume.
    let slab = [0, 1, 2, 3, 4, 5, 6, 7].map(|n: i32| {
        let (x, z) = ((n & 1) * 6000, (n >> 1 & 1) * 6000);
        at(x, x + (n >> 2) * 3, z)
    });
    close(&Hull::new(&slab).unwrap(), 6001.0 * 6001.0 * 4.0);
}

fn clicked(kind: SelectionKind, points: &[[i32; 3]]) -> Selection {
    let mut selection = Selection::new(kind);
    for (i, &[x, y, z]) in points.iter().enumerate() {
        if i == 0 {
            selection.first(at(x, y, z));
        } else {
            selection.second(at(x, y, z), 20).unwrap();
        }
    }
    selection
}

fn bounds(selection: &Selection) -> BlockBox {
    selection.region().unwrap().bounds()
}

#[test]
fn incomplete_selections_say_what_is_missing() {
    use SelectionError as E;
    use SelectionKind as K;
    for (kind, error) in [
        (K::Cuboid, E::MissingFirst),
        (K::Extend, E::MissingFirst),
        (
            K::Polygon,
            E::MissingPoints {
                placed: 0,
                needed: 3,
            },
        ),
        (K::Ellipsoid, E::MissingCenter),
        (K::Sphere, E::MissingCenter),
        (K::Cylinder, E::MissingCenter),
        (K::Convex, E::MissingFirst),
        (K::Fuzzy, E::MissingBlocks),
    ] {
        let mut selection = Selection::new(kind);
        assert_eq!(selection.region().unwrap_err(), error);
        assert!(selection.points().is_empty() && selection.shift([1; 3]).is_err());
        assert!(selection.resize(&Sides::outset(1, Along::All)).is_err());
        assert_eq!(SelectionKind::parse(kind.name()), Some(kind));
    }
    let corner = clicked(K::Cuboid, &[[1, 2, 3]]);
    assert_eq!(corner.region().unwrap_err(), E::MissingSecond);
    for kind in [K::Extend, K::Ellipsoid, K::Sphere, K::Cylinder, K::Convex] {
        assert_eq!(clicked(kind, &[[1, 2, 3]]).region().unwrap().volume(), 1);
    }
    assert_eq!(SelectionKind::parse("hull"), Some(K::Convex));
    assert_eq!(SelectionKind::parse("cube"), None);
}

#[test]
fn clicks_follow_the_rules_of_the_kind() {
    use SelectionKind as K;
    let mut cuboid = clicked(K::Cuboid, &[[5, 5, 5], [-1, 9, 5]]);
    assert_eq!(cuboid.first(at(5, 5, 5)), Click::Unchanged);
    assert_eq!(cuboid.first(at(0, 5, 5)), Click::Changed);
    assert_eq!(bounds(&cuboid), area([-1, 5, 5], [0, 9, 5]));

    let mut extend = clicked(K::Extend, &[[0, 0, 0], [4, 0, -2], [1, 9, 0]]);
    assert_eq!(extend.second(at(1, 1, -1), 0), Ok(Click::Unchanged));
    assert_eq!(bounds(&extend), area([0, 0, -2], [4, 9, 0]));

    // The radii only grow; those of a sphere follow the click.
    let ellipsoid = clicked(K::Ellipsoid, &[[10, 10, 10], [13, 10, 9], [8, 6, 10]]);
    assert_eq!(bounds(&ellipsoid), area([7, 6, 9], [13, 14, 11]));
    let mut sphere = clicked(K::Sphere, &[[10, 10, 10], [13, 14, 10]]);
    assert_eq!(bounds(&sphere), area([5; 3], [15; 3]));
    assert_eq!(sphere.second(at(11, 11, 10), 0), Ok(Click::Changed));
    assert_eq!(bounds(&sphere), area([8; 3], [12; 3]));
    assert_eq!(sphere.points(), [at(10, 10, 10)]);

    let cylinder = clicked(K::Cylinder, &[[0, 64, 0], [3, 70, 1], [0, 60, -2]]);
    assert_eq!(bounds(&cylinder), area([-3, 60, -2], [3, 70, 2]));

    let mut polygon = clicked(K::Polygon, &[[0, 5, 0], [9, 7, 0], [9, 2, 9]]);
    assert_eq!(bounds(&polygon), area([0, 2, 0], [9, 7, 9]));
    assert_eq!(polygon.second(at(9, 3, 9), 3), Ok(Click::Unchanged));
    let full = Err(SelectionError::TooManyPoints { limit: 3 });
    assert_eq!(polygon.second(at(0, 99, 9), 3), full);
    assert_eq!(bounds(&polygon), area([0, 2, 0], [9, 7, 9]));

    let mut convex = clicked(K::Convex, &[[0; 3], [5; 3], [0, 5, 0], [0; 3]]);
    assert_eq!(
        convex.points(),
        [at(0, 0, 0), at(5, 5, 5), at(0, 5, 0), at(0, 0, 0)]
    );
    assert!(convex.second(at(1, 1, 1), 4).is_err());
    assert_eq!(convex.first(at(1, 1, 1)), Click::Changed);
    assert_eq!(convex.points().len(), 1);
}

#[test]
fn fuzzy_selections_take_the_blocks_a_search_found() {
    let mut selection = Selection::new(SelectionKind::Fuzzy);
    assert_eq!(selection.first(at(0, 0, 0)), Click::Search);
    let found = |x| {
        let pos = at(x, 0, 0);
        FoundBlocks::new([(pos.section(), BlockSet::from_iter([pos.index()]))]).unwrap()
    };
    let Selection::Fuzzy(fuzzy) = &mut selection else {
        panic!("another kind");
    };
    fuzzy.replace(found(3));
    let running = fuzzy.0.clone().unwrap();
    fuzzy.add(found(40));
    assert_eq!(
        (running.volume(), selection.region().unwrap().volume()),
        (1, 2)
    );
    assert_eq!(selection.shift([1, 0, 0]), Err(SelectionError::FixedPlace));
    let cuboid = selection.converted(SelectionKind::Cuboid);
    assert_eq!(bounds(&cuboid), area([3, 0, 0], [40, 0, 0]));
}

#[test]
fn sides_move_outwards_and_inwards() {
    let east = [1, 0, 0];
    let start = area([0; 3], [9; 3]);
    let after = |sides: Sides| sides.apply(&start).unwrap();
    assert_eq!(
        after(Sides::expand(east, 5, 2)),
        area([-2, 0, 0], [14, 9, 9])
    );
    assert_eq!(
        after(Sides::expand([-1, 0, 1], 5, 0)),
        area([-5, 0, 0], [9, 9, 14])
    );
    // Contracting down takes layers off the top.
    assert_eq!(
        after(Sides::contract([0, -1, 0], 3, 1)),
        area([0, 1, 0], [9, 6, 9])
    );
    assert_eq!(
        after(Sides::outset(2, Along::Horizontal)),
        area([-2, 0, -2], [11, 9, 11])
    );
    assert_eq!(
        after(Sides::outset(-4, Along::Vertical)),
        area([0, 4, 0], [9, 5, 9])
    );
    assert_eq!(
        after(Sides::to_heights(&start, -64, 319)),
        area([0, -64, 0], [9, 319, 9])
    );
    assert_eq!(
        after(Sides::to_heights(&start, 20, 30)),
        area([0, 20, 0], [9, 30, 9])
    );
    let gone = Sides::contract(east, 10, 0).apply(&start);
    assert_eq!(gone, Err(SelectionError::TooSmall));
    let far = Sides::expand(east, i32::MAX, 0).apply(&start);
    assert_eq!(far, Err(SelectionError::TooFar));
}

#[test]
fn each_kind_changes_its_size_only_where_it_can() {
    use SelectionKind as K;
    let points = [[9, 0, 9], [0, 9, 0], [9, 5, 0]];
    let all = Sides::outset(1, Along::All);
    let one = Sides::expand([1, 0, 0], 1, 0);
    let both = Sides::expand([1, 0, 0], 1, 1);
    let up = Sides::expand([0, 1, 0], 1, 0);
    let too_small = Sides::outset(-40, Along::Vertical);
    // For each kind: whether it can do each of these.
    for (kind, can) in [
        (K::Cuboid, [true, true, true, true]),
        (K::Extend, [true, true, true, true]),
        (K::Polygon, [false, false, false, true]),
        (K::Ellipsoid, [true, false, true, false]),
        (K::Sphere, [true, false, true, false]),
        (K::Cylinder, [true, false, true, true]),
        (K::Convex, [false, false, false, false]),
    ] {
        let selection = clicked(kind, &points);
        for (sides, can) in [all, one, both, up].iter().zip(can) {
            let mut changed = selection.clone();
            assert_eq!(changed.resize(sides).is_ok(), can, "{kind:?} {sides:?}");
            if can {
                assert_eq!(bounds(&changed), sides.apply(&bounds(&selection)).unwrap());
            } else {
                assert_eq!(changed, selection);
            }
        }
        let mut same = selection.clone();
        assert!(same.resize(&too_small).is_err() && same.shift([i32::MAX, 0, 0]).is_err());
        assert_eq!(same, selection, "a failed change changes nothing");
        same.shift([-20, 3, 1]).unwrap();
        let (before, after) = (selection.region().unwrap(), same.region().unwrap());
        assert_eq!(after.volume(), before.volume());
        assert_eq!(
            after.bounds().min(),
            before.bounds().min().offset([-20, 3, 1])
        );
    }
    // The corners stay the ones that were clicked.
    let mut cuboid = clicked(K::Cuboid, &points[..2]);
    cuboid.resize(&one).unwrap();
    assert_eq!(cuboid.points(), [at(10, 0, 9), at(0, 9, 0)]);
}

#[test]
fn another_kind_takes_over_what_it_can() {
    use SelectionKind as K;
    let around = area([-5, 60, 3], [4, 70, 12]);
    for from in [K::Cuboid, K::Extend] {
        let selection = clicked(from, &[[4, 60, 12], [-5, 70, 3]]);
        assert_eq!(selection.converted(from), selection);
        for to in [K::Extend, K::Cuboid, K::Polygon, K::Ellipsoid, K::Cylinder] {
            let converted = selection.converted(to);
            assert_eq!((converted.kind(), bounds(&converted)), (to, around));
        }
        let polygon = selection.converted(K::Polygon).region().unwrap();
        assert_eq!(polygon.volume(), around.volume());
        for to in [K::Sphere, K::Convex, K::Fuzzy] {
            assert_eq!(selection.converted(to), Selection::new(to));
        }
    }
    let round = clicked(K::Sphere, &[[0; 3], [3, 0, 0]]);
    assert_eq!(bounds(&round.converted(K::Cuboid)), area([-3; 3], [3; 3]));
    assert_eq!(round.converted(K::Cylinder), Selection::new(K::Cylinder));
    let half = clicked(K::Cuboid, &[[0; 3]]);
    assert_eq!(half.converted(K::Extend), Selection::new(K::Extend));
}

#[test]
fn a_region_serves_as_a_shape() {
    let region = clicked(SelectionKind::Cuboid, &[[0; 3], [1; 3]])
        .region()
        .unwrap();
    assert!(region.exceeds(7) && !region.exceeds(8));
    let shape: Arc<dyn Shape> = region;
    assert_eq!(shape.blocks_in(SectionPos::new(0, 0, 0)).count(), 8);
}

#[test]
fn a_shell_is_what_touches_the_outside() {
    for seed in 0..8 {
        let mut rng = Rng::new(seed);
        let radii = [0; 3].map(|_| f64::from(rng.below(20)));
        let center = point(&mut rng, 20);
        let body: Arc<dyn Shape> = Arc::new(Ellipsoid::new(center, radii));
        let holds = |pos: BlockPos| body.blocks_in(pos.section()).contains(pos.index());
        for (shell, sides) in [
            (Shell::closed(Arc::clone(&body)), 6),
            (Shell::open(Arc::clone(&body)), 4),
        ] {
            let steps = [
                [1, 0, 0],
                [-1, 0, 0],
                [0, 0, 1],
                [0, 0, -1],
                [0, 1, 0],
                [0, -1, 0],
            ];
            for chunk in body.bounds().chunks() {
                for y in body.bounds().section_heights() {
                    let section = chunk.section(y);
                    let blocks = shell.blocks_in(section);
                    for index in BlockIndex::all() {
                        let pos = section.block(index);
                        let is_edge = steps[..sides].iter().any(|&by| !holds(pos.offset(by)));
                        let expected = holds(pos) && is_edge;
                        assert_eq!(blocks.contains(index), expected, "seed {seed}, {pos:?}");
                    }
                }
            }
        }
    }
}

/// Every block in and around the bounds of a shape, with whether it is part of it.
fn check(shape: &dyn Shape, seed: u64, expected: impl Fn(BlockPos) -> bool) {
    let around = shape.bounds().grown(2);
    for chunk in around.chunks() {
        for section in around.section_heights().map(|y| chunk.section(y)) {
            let blocks = shape.blocks_in(section);
            for index in BlockIndex::all() {
                let pos = section.block(index);
                assert_eq!(
                    blocks.contains(index),
                    expected(pos),
                    "{seed}, {pos:?}, {shape:?}"
                );
            }
        }
    }
}

#[test]
fn cones_equal_the_slow_version() {
    for seed in SEEDS {
        let mut rng = Rng::new(seed);
        let base = point(&mut rng, 20);
        let radii = [0; 2].map(|_| rng.below(22));
        let height = within(&mut rng, 1, 25);
        let up = if seed % 2 == 0 { 1 } else { -1 };
        let holds = |x: i32, layer: i32, z: i32| {
            let [along, across, rest] = [
                2 * i128::from(x),
                2 * i128::from(z),
                i128::from(height - layer),
            ];
            let [wide, deep] = radii.map(|radius| i128::from(2 * radius + 1));
            let height = i128::from(height);
            let distance = (along * deep).pow(2) + (across * wide).pow(2);
            layer >= 0 && rest > 0 && distance * height.pow(2) <= (wide * deep * rest).pow(2)
        };
        let from_base = |at: BlockPos| (at.x - base.x, (at.y - base.y) * up, at.z - base.z);
        let tip = base.y + (height - 1) * up;
        let cone = Cone::new(base, radii.map(f64::from), tip);
        check(&cone, seed, |at| {
            let (x, layer, z) = from_base(at);
            holds(x, layer, z)
        });
        let thick = within(&mut rng, 1, 4);
        let steps: Vec<_> = (-thick..=thick)
            .flat_map(|x| (0..=thick).map(move |y| (x, y)))
            .flat_map(|(x, y)| (-thick..=thick).map(move |z| (x, y, z)))
            .filter(|(x, y, z)| x.abs() + y + z.abs() <= thick)
            .collect();
        check(&cone.hollow(thick.unsigned_abs()), seed, |at| {
            let (x, layer, z) = from_base(at);
            let is_inside = |&(dx, dy, dz): &(i32, i32, i32)| holds(x + dx, layer + dy, z + dz);
            holds(x, layer, z) && !steps.iter().all(is_inside)
        });
    }
}

#[test]
fn pyramids_get_two_blocks_narrower_with_each_layer() {
    for seed in SEEDS {
        let mut rng = Rng::new(seed);
        let base = point(&mut rng, 20);
        let size = within(&mut rng, 1, 30);
        let pyramid = Pyramid::new(base, size.unsigned_abs());
        let by = size - 1;
        let bounds = BlockBox::new(base.offset([-by, 0, -by]), base.offset([by, by, by]));
        assert_eq!(pyramid.bounds(), bounds);
        check(&pyramid, seed, |at| {
            let up = at.y - base.y;
            let aside = (at.x - base.x).abs().max((at.z - base.z).abs());
            up >= 0 && aside <= by - up
        });
    }
}

#[test]
fn tapered_shapes_fill_their_box_from_the_base_to_a_point_or_a_ridge() {
    let area = |max| BlockBox::new(BlockPos::new(0, 0, 0), max);
    let width = |shape: &dyn Shape, y: i32| {
        let holds = |x: i32, z: i32| {
            let at = BlockPos::new(x, y, z);
            shape.blocks_in(at.section()).contains(at.index())
        };
        let count = |all: Vec<bool>| all.into_iter().filter(|&holds| holds).count();
        let along = count((0..40).map(|x| holds(x, 5)).collect());
        (along, count((0..40).map(|z| holds(10, z)).collect()))
    };
    // As steep as stairs.
    let roof = Tapered::pyramid(area(BlockPos::new(20, 5, 10)));
    let widths: Vec<_> = (0..7).map(|y| width(&roof, y)).collect();
    let expected = [
        (21, 11),
        (19, 9),
        (17, 7),
        (15, 5),
        (13, 3),
        (11, 1),
        (0, 0),
    ];
    assert_eq!(widths, expected);
    let cone = Tapered::cone(area(BlockPos::new(20, 20, 20)));
    assert_eq!(width(&cone, 20), (0, 1));
    let corner = BlockPos::new(0, 0, 0);
    assert!(!cone.blocks_in(corner.section()).contains(corner.index()));
    assert!(roof.blocks_in(corner.section()).contains(corner.index()));
    let flat = Tapered::pyramid(area(BlockPos::new(20, 0, 10)));
    assert_eq!(width(&flat, 0), (21, 11));
}
