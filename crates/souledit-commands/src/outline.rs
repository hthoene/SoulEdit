//! What shows a selection to a player: thin bars along its edges and marked points, only as far
//! as the player can see and never more than a fixed number.

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{Line, Selection};

use crate::settings::Outline;

/// Marks shown at most, whatever the selection is. Each is an entity on the client.
pub const MAX_MARKS: usize = 400;

/// Points marked at most.
const MAX_POINTS: usize = 64;
/// Width of the cube around a marked block, a little more than the block.
const CUBE_WIDTH: f32 = 1.04;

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
    use souledit_core::common::shape::SelectionKind;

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
