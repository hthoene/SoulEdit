//! What shows a selection to a player: thin bars along its edges and marked points, only as far
//! as the player can see and never more than a fixed number. Or, for those with a client mod that
//! draws selections by itself, the lines of text it reads.

use std::collections::HashMap;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{
    ConvexSelection, CuboidSelection, CylinderSelection, EllipsoidSelection, ExtendSelection, Hull,
    Line, PolygonSelection, Region as _, Selection, SphereSelection,
};

use crate::settings::Outline;

/// Marks shown at most, whatever the selection is. Each is an entity on the client.
pub const MAX_MARKS: usize = 400;

/// Points marked at most.
const MAX_POINTS: usize = 64;
/// Width of the cube around a marked block, a little more than the block.
const CUBE_WIDTH: f32 = 1.04;

/// A selection with more points goes to the client mod as the box around it.
const MAX_TOLD_POINTS: usize = 256;
/// A greeting of the client mod is not longer.
const MAX_GREETING: usize = 16;

/// The versions of the client mod's protocol from which on it knows round shapes and bodies between
/// any points.
const KNOWS_ROUND: u32 = 1;
const KNOWS_BODIES: u32 = 3;

/// One visible part of the outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// A bar along an edge.
    Bar(Line),
    /// The first point.
    First(BlockPos),
    /// Any other point.
    Further(BlockPos),
}

/// How to show a mark: a block that is stretched, turned and moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose<'a> {
    /// Where it is centred.
    pub at: [f64; 3],
    /// The block.
    pub block: &'a str,
    /// Its size along x, y and z before it is turned.
    pub scale: [f32; 3],
    /// How it is turned, as a quaternion (x, y, z, w).
    pub rotation: [f32; 4],
    /// From its centre to the corner the block starts from.
    pub corner: [f32; 3],
}

/// What a player sees within `reach` blocks along each axis around `eye` of the frame around a box.
pub fn frame(area: BlockBox, eye: [f64; 3], reach: f64) -> Vec<Mark> {
    let mut marks = marks(&Selection::Cuboid(area.into()), eye, reach);
    marks.retain(|mark| matches!(mark, Mark::Bar(_)));
    marks
}

/// What a player sees of a selection within `reach` blocks along each axis around `eye`. An
/// incomplete selection has only points.
pub fn marks(selection: &Selection, eye: [f64; 3], reach: f64) -> Vec<Mark> {
    let points = selection.points();
    let mut marks: Vec<Mark> = points
        .iter()
        .take(MAX_POINTS)
        .enumerate()
        .filter(|(_, at)| {
            let at = [at.x, at.y, at.z].map(f64::from);
            at.iter()
                .zip(eye)
                .all(|(at, eye)| (at - eye).abs() <= reach)
        })
        .map(|(index, &at)| match index {
            0 => Mark::First(at),
            _ => Mark::Further(at),
        })
        .collect();
    if let Ok(region) = selection.region() {
        let lines = region.outline().into_iter();
        marks.extend(
            lines
                .filter_map(|line| visible(line, eye, reach))
                .map(Mark::Bar),
        );
    }
    marks.truncate(MAX_MARKS);
    marks
}

/// The version of its protocol that the client mod greets with, `v|3`. `None` for anything else.
pub fn greeting(message: &[u8]) -> Option<u32> {
    if message.len() > MAX_GREETING {
        return None;
    }
    let version = std::str::from_utf8(message).ok()?.strip_prefix("v|")?;
    let is_number = version.bytes().all(|c| c.is_ascii_digit());
    version.parse().ok().filter(|_| is_number)
}

/// What the client mod reads to draw a selection: one message each, the first of which takes away
/// what it has drawn before. A mod of an older version gets the box around a shape it does not know.
pub fn told(selection: Option<&Selection>, version: u32) -> Vec<String> {
    match selection {
        Some(Selection::Cuboid(corners)) => box_between(corners),
        Some(
            Selection::Ellipsoid(EllipsoidSelection(Some(area)))
            | Selection::Sphere(SphereSelection(EllipsoidSelection(Some(area)))),
        ) if version >= KNOWS_ROUND => {
            let ([x, y, z], [rx, ry, rz]) = round(area);
            vec![
                "s|ellipsoid".to_owned(),
                format!("e|0|{x}|{y}|{z}"),
                format!("e|1|{rx}|{ry}|{rz}"),
            ]
        }
        Some(Selection::Cylinder(CylinderSelection(Some(area)))) if version >= KNOWS_ROUND => {
            let ([x, y, z], [rx, _, rz]) = round(area);
            vec![
                "s|cylinder".to_owned(),
                format!("cyl|{x}|{y}|{z}|{rx}|{rz}"),
                format!("mm|{}|{}", area.min().y, area.max().y),
            ]
        }
        Some(Selection::Polygon(polygon)) if polygon.corners.len() <= MAX_TOLD_POINTS => {
            polygon_of(polygon)
        }
        Some(Selection::Convex(body))
            if version >= KNOWS_BODIES && body.points.len() <= MAX_TOLD_POINTS =>
        {
            body_between(body)
        }
        Some(Selection::Extend(ExtendSelection(Some(area)))) => box_between(&(*area).into()),
        other => {
            let region = other.and_then(|selection| selection.region().ok());
            box_between(
                &region.map_or_else(CuboidSelection::default, |region| region.bounds().into()),
            )
        }
    }
}

fn box_between(corners: &CuboidSelection) -> Vec<String> {
    let volume = corners.area().map_or(1, |area| area.volume());
    let mut lines = vec!["s|cuboid".to_owned()];
    let points = [corners.first, corners.second].into_iter().enumerate();
    lines.extend(points.filter_map(|(id, at)| Some(point(id, at?, volume))));
    lines
}

fn point(id: usize, at: BlockPos, volume: u64) -> String {
    format!("p|{id}|{}|{}|{}|{volume}", at.x, at.y, at.z)
}

/// The block in the middle of a box and how far it reaches from there. The mod takes whole numbers
/// only, so where the middle is between two blocks this reaches one block too far on one side.
fn round(area: &BlockBox) -> ([i32; 3], [u32; 3]) {
    let (min, size) = (area.min(), area.size());
    let middle = |min: i32, size: u32| min.saturating_add_unsigned((size - 1) / 2);
    let center = [
        middle(min.x, size[0]),
        middle(min.y, size[1]),
        middle(min.z, size[2]),
    ];
    (center, size.map(|size| size / 2))
}

fn polygon_of(polygon: &PolygonSelection) -> Vec<String> {
    let region = Selection::Polygon(polygon.clone()).region();
    let volume = region.map_or(1, |region| region.volume());
    let corners = polygon.corners.iter().enumerate();
    let mut lines = vec!["s|polygon2d".to_owned()];
    lines.extend(corners.map(|(id, [x, z])| format!("p2|{id}|{x}|{z}|{volume}")));
    if !polygon.corners.is_empty() {
        let [low, high] = polygon.heights;
        lines.push(format!("mm|{low}|{high}"));
    }
    lines
}

fn body_between(body: &ConvexSelection) -> Vec<String> {
    let mut lines = vec!["s|polyhedron".to_owned()];
    let Some(hull) = Hull::new(&body.points) else {
        return lines;
    };
    let volume = hull.volume();
    let mut ids = HashMap::new();
    for &at in &body.points {
        let id = ids.len();
        ids.entry(at).or_insert_with(|| {
            lines.push(point(id, at, volume));
            id
        });
    }
    lines.extend(hull.faces().filter_map(|corners| {
        let [a, b, c] = corners.map(|at| ids.get(&at));
        Some(format!("poly|{}|{}|{}", a?, b?, c?))
    }));
    lines
}

/// The part of a line in the cube around `eye`.
fn visible(line: Line, eye: [f64; 3], reach: f64) -> Option<Line> {
    let (mut start, mut end) = (0.0_f64, 1.0_f64);
    for ((from, to), eye) in line.from.into_iter().zip(line.to).zip(eye) {
        let (low, high) = (eye - reach, eye + reach);
        let way = to - from;
        if way.abs() < f64::EPSILON {
            if from < low || from > high {
                return None;
            }
            continue;
        }
        let (a, b) = ((low - from) / way, (high - from) / way);
        start = start.max(a.min(b));
        end = end.min(a.max(b));
    }
    if start >= end {
        return None;
    }
    // The ends stay exactly as they are where nothing is cut off, so that unchanged lines are
    // recognised.
    let at = |part: f64| std::array::from_fn(|i| line.from[i] + (line.to[i] - line.from[i]) * part);
    Some(Line {
        from: if start > 0.0 { at(start) } else { line.from },
        to: if end < 1.0 { at(end) } else { line.to },
    })
}

impl Mark {
    /// How to show it.
    pub fn pose<'a>(&self, settings: &'a Outline) -> Pose<'a> {
        match self {
            Self::Bar(line) => bar(line, settings),
            Self::First(at) => cube(*at, &settings.first_block),
            Self::Further(at) => cube(*at, &settings.point_block),
        }
    }
}

fn cube(at: BlockPos, block: &str) -> Pose<'_> {
    Pose {
        at: [at.x, at.y, at.z].map(|n| f64::from(n) + 0.5),
        block,
        scale: [CUBE_WIDTH; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        corner: [-CUBE_WIDTH / 2.0; 3],
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "lengths and directions need no more digits"
)]
fn bar<'a>(line: &Line, settings: &'a Outline) -> Pose<'a> {
    let width = settings.line_width as f32;
    let way: [f64; 3] = std::array::from_fn(|i| line.to[i] - line.from[i]);
    let length = way.iter().map(|n| n * n).sum::<f64>().sqrt();
    // The bar lies along x and is turned the shortest way. Both ends look alike, so it never has
    // to turn by more than a quarter.
    let sign = if way[0] < 0.0 { -1.0 } else { 1.0 };
    let [x, y, z] = way.map(|n| n * sign / length.max(f64::MIN_POSITIVE));
    let w = 1.0 + x;
    let norm = (w * w + y * y + z * z).sqrt();
    let rotation = [0.0, -z / norm, y / norm, w / norm].map(|n| n as f32);
    let scale = [length as f32 + width, width, width];
    Pose {
        at: std::array::from_fn(|i| f64::midpoint(line.from[i], line.to[i])),
        block: &settings.line_block,
        scale,
        rotation,
        corner: turned(scale.map(|n| -n / 2.0), rotation),
    }
}

/// A vector turned by a quaternion.
fn turned(v: [f32; 3], [x, y, z, w]: [f32; 4]) -> [f32; 3] {
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let once = cross([x, y, z], v).map(|n| n * 2.0);
    let twice = cross([x, y, z], once);
    std::array::from_fn(|i| v[i] + w * once[i] + twice[i])
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use souledit_core::common::pos::SectionPos;
    use souledit_core::common::section::BlockSet;
    use souledit_core::common::shape::{FoundBlocks, FuzzySelection, SelectionKind};

    use super::*;

    fn cuboid(a: [i32; 3], b: [i32; 3]) -> Selection {
        let mut selection = Selection::new(SelectionKind::Cuboid);
        selection.first(BlockPos::new(a[0], a[1], a[2]));
        selection
            .second(BlockPos::new(b[0], b[1], b[2]), 20)
            .unwrap();
        selection
    }

    fn bars(marks: &[Mark]) -> Vec<Line> {
        let bars = marks.iter().filter_map(|mark| match mark {
            Mark::Bar(line) => Some(*line),
            _ => None,
        });
        bars.collect()
    }

    #[test]
    fn a_small_box_has_twelve_edges_and_two_points() {
        let marks = marks(&cuboid([0, 60, 0], [4, 62, 4]), [0.0, 64.0, 0.0], 100.0);
        assert_eq!((marks.len(), bars(&marks).len()), (14, 12));
        let area = BlockBox::new(BlockPos::new(0, 60, 0), BlockPos::new(4, 62, 4));
        assert_eq!(frame(area, [0.0, 64.0, 0.0], 100.0).len(), 12);
        let mut single = Selection::new(SelectionKind::Cuboid);
        single.first(BlockPos::new(1, 2, 3));
        assert_eq!(super::marks(&single, [0.0; 3], 9.0).len(), 1);
    }

    #[test]
    fn a_huge_box_is_cut_to_what_can_be_seen() {
        let huge = cuboid([-10_000, 0, 0], [10_000, 100, 10_000]);
        let shown = bars(&marks(&huge, [0.0, 64.0, 0.0], 100.0));
        // Two long edges and nothing of the corners.
        assert_eq!(shown.len(), 2);
        for line in shown {
            assert_eq!((line.from[0].abs(), line.to[0].abs()), (100.0, 100.0));
        }
        assert_eq!(marks(&huge, [0.0, 64.0, 5_000.0], 100.0), []);
    }

    #[test]
    fn every_shape_stays_below_the_limit() {
        for &kind in SelectionKind::ALL {
            let mut selection = cuboid([-9, 0, -9], [9, 40, 9]).converted(kind);
            if selection.points().is_empty() {
                selection.first(BlockPos::new(0, 0, 0));
            }
            if kind == SelectionKind::Convex {
                for n in 0..500 {
                    let at = BlockPos::new(n * 37 % 50, n * 17 % 60, n * 23 % 70);
                    selection.second(at, 1_000).unwrap();
                }
            }
            let shown = marks(&selection, [0.0; 3], 1e6);
            assert!(shown.len() <= MAX_MARKS);
            assert_eq!(shown.is_empty(), kind == SelectionKind::Fuzzy);
        }
    }

    /// A selection of this kind after these clicks.
    fn clicked(kind: SelectionKind, points: &[[i32; 3]]) -> Selection {
        let mut selection = Selection::new(kind);
        for (index, &[x, y, z]) in points.iter().enumerate() {
            let at = BlockPos::new(x, y, z);
            if index == 0 {
                selection.first(at);
            } else {
                selection.second(at, 1_000).unwrap();
            }
        }
        selection
    }

    #[test]
    fn the_client_mod_is_told_every_shape() {
        use SelectionKind as Kind;
        let two = &[[10, 64, 10], [12, 65, 13]][..];
        let four = &[[0, 0, 0], [4, 0, 0], [0, 4, 0], [0, 0, 4]][..];
        let as_box = "s|cuboid p|0|10|64|10|24 p|1|12|65|13|24";
        for (kind, points, lines) in [
            (Kind::Cuboid, two, as_box),
            (Kind::Cuboid, &two[..1], "s|cuboid p|0|10|64|10|1"),
            (Kind::Extend, two, as_box),
            (
                Kind::Polygon,
                &two[..1],
                "s|polygon2d p2|0|10|10|1 mm|64|64",
            ),
            (
                Kind::Polygon,
                &[[0, 5, 0], [2, 7, 0], [2, 6, 2], [0, 5, 2]],
                "s|polygon2d p2|0|0|0|27 p2|1|2|0|27 p2|2|2|2|27 p2|3|0|2|27 mm|5|7",
            ),
            (Kind::Ellipsoid, two, "s|ellipsoid e|0|10|64|10 e|1|2|1|3"),
            (
                Kind::Sphere,
                &two[..1],
                "s|ellipsoid e|0|10|64|10 e|1|0|0|0",
            ),
            (Kind::Cylinder, two, "s|cylinder cyl|10|64|10|2|3 mm|64|65"),
            (Kind::Convex, &two[..1], "s|polyhedron p|0|10|64|10|1"),
            (
                Kind::Convex,
                &four[..3],
                "s|polyhedron p|0|0|0|0|15 p|1|4|0|0|15 p|2|0|4|0|15 poly|0|1|2",
            ),
            (Kind::Fuzzy, &[], "s|cuboid"),
        ] {
            let told = told(Some(&clicked(kind, points)), 3).join(" ");
            assert_eq!(told, lines, "{kind:?}");
        }
        for &kind in SelectionKind::ALL {
            let told = told(Some(&Selection::new(kind)), 3);
            assert_eq!(told.len(), 1, "{kind:?}");
        }
        assert_eq!(told(None, 3), ["s|cuboid"]);
        // A body with a corner clicked twice: four corners and four sides, each corner on three.
        let mut points = four.to_vec();
        points.push(four[0]);
        let body = told(Some(&clicked(Kind::Convex, &points)), 3);
        let of = |kind: &str| body.iter().filter(|line| line.starts_with(kind)).count();
        assert_eq!((body.len(), of("p|"), of("poly|")), (9, 4, 4));
        for corner in ["0", "1", "2", "3"] {
            let sides = body.iter().filter_map(|line| line.strip_prefix("poly|"));
            assert_eq!(sides.filter(|side| side.contains(corner)).count(), 3);
        }
        let found = FoundBlocks::new([(SectionPos::new(0, 4, 0), BlockSet::FULL)]);
        let fuzzy = Selection::Fuzzy(FuzzySelection(found.map(Arc::new)));
        let lines = ["s|cuboid", "p|0|0|64|0|4096", "p|1|15|79|15|4096"];
        assert_eq!(told(Some(&fuzzy), 3), lines);
    }

    #[test]
    fn an_older_client_mod_is_told_the_box_around_what_it_does_not_know() {
        use SelectionKind as Kind;
        let points = [[10, 64, 10], [12, 65, 13], [11, 70, 9], [10, 60, 10]];
        for (kind, since) in [
            (Kind::Cuboid, 0),
            (Kind::Extend, 0),
            (Kind::Polygon, 0),
            (Kind::Ellipsoid, 1),
            (Kind::Sphere, 1),
            (Kind::Cylinder, 1),
            (Kind::Convex, 3),
        ] {
            let selection = clicked(kind, &points);
            let newest = told(Some(&selection), 9);
            let area = selection.region().unwrap().bounds();
            for version in 0..5 {
                let lines = told(Some(&selection), version);
                if version >= since {
                    assert_eq!(lines, newest, "{kind:?} {version}");
                } else {
                    assert_eq!(lines, box_between(&area.into()), "{kind:?} {version}");
                }
            }
        }
        let far = |n: i32| [n * 37 % 50, n * 17 % 60, n * 23 % 70];
        let many: Vec<_> = (0..300).map(far).collect();
        for kind in [Kind::Convex, Kind::Polygon] {
            assert_eq!(told(Some(&clicked(kind, &many)), 3).len(), 3);
        }
    }

    #[test]
    fn only_a_version_is_a_greeting() {
        assert_eq!(greeting(b"v|3"), Some(3));
        assert_eq!(greeting(b"v|0"), Some(0));
        for other in [
            "",
            "v",
            "v|",
            "v|-1",
            "v|+3",
            "v|3|4",
            "v|99999999999",
            "s|cuboid",
            "V|3",
        ] {
            assert_eq!(greeting(other.as_bytes()), None, "{other}");
        }
        assert_eq!(greeting(&[b'v', b'|', 0xff]), None);
        assert_eq!(greeting(&[b"v|".as_slice(), &[b'0'; 9_000]].concat()), None);
    }

    #[test]
    fn a_bar_reaches_from_end_to_end() {
        let ends = [
            [5.0, 0.0, 0.0],
            [-5.0, 0.0, 0.0],
            [0.0, 7.0, 0.0],
            [0.0, 0.0, -3.0],
            [-2.0, 3.0, 6.0],
        ];
        for to in ends {
            let line = Line { from: [0.0; 3], to };
            let settings = Outline::default();
            let pose = bar(&line, &settings);
            // Both ends of the middle axis of the turned bar.
            for (x, end) in [(0.0, -1.0), (1.0, 1.0)] {
                let inside = [x, 0.5, 0.5];
                let v = std::array::from_fn(|i| inside[i] * pose.scale[i]);
                let v = turned(v, pose.rotation);
                let sign = if to[0] < 0.0 { -1.0 } else { 1.0 };
                for i in 0..3 {
                    let at = pose.at[i] + f64::from(pose.corner[i] + v[i]);
                    let wanted = to[i] / 2.0 + end * sign * to[i] / 2.0;
                    assert!((at - wanted).abs() < 0.05, "{to:?} {i}: {at} {wanted}");
                }
            }
        }
    }
}
