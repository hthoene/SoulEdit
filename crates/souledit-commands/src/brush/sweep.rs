//! `/brush sweep`: pastes the clipboard again and again along a curve through all clicked points.

use std::ops::ControlFlow;
use std::sync::Arc;

use souledit_core::clipboard::{Filter, Pieces};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{Bend, bent};
use souledit_core::common::state::{Direction, Fact, Turn};
use souledit_core::op::Operation;
use soulkit::arguments;
use soulkit::command::Or;
use soulkit::command::kind::Whole;
use soulkit::message::Message;

use super::points::collect;
use super::{Brush, binds, checked_size, heading, turn_between};
use crate::SoulEdit;
use crate::limits::DEFAULT_BRUSH_RADIUS;

arguments! {
    struct Input for SoulEdit {
        copies: i32 = Or(Whole(-1, 10_000), "-1"),
    }
}

/// So many blocks before and behind one tell which way the curve goes there.
const AROUND: usize = 3;

/// The places on a curve where copies stand: one after the other for `None`, otherwise that many at
/// equal distances.
fn places(length: usize, thickness: usize, copies: Option<usize>) -> Vec<usize> {
    match copies {
        None => (0..length).step_by(thickness.max(1)).collect(),
        Some(1) => vec![length / 2],
        Some(copies) => {
            let copies = copies.min(length);
            let last = copies.saturating_sub(1).max(1);
            (0..copies).map(|n| n * (length - 1) / last).collect()
        }
    }
}

/// The horizontal direction of a curve at each of its blocks; where it goes straight up or down that
/// of the block before.
fn directions(curve: &[BlockPos]) -> Vec<Direction> {
    let mut now = Direction::South;
    let ways = curve.iter().enumerate().map(|(n, _)| {
        let from = curve[n.saturating_sub(AROUND)];
        let to = curve[(n + AROUND).min(curve.len() - 1)];
        let way = [to.x - from.x, to.z - from.z];
        if way != [0, 0] {
            now = heading(way.map(f64::from));
        }
        now
    });
    ways.collect()
}

pub const BRUSH: Brush = Brush::new(
    binds(&["sweep"], "souledit.brush.sweep", "brush.sweep", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let all = target.clipboards.as_ref();
        let held = all.ok_or_else(|| Message::new("clipboard.empty"))?.first();
        call.takes_first();
        let points = match collect(call, target)? {
            ControlFlow::Break(stroked) => return Ok(stroked),
            ControlFlow::Continue(points) => points,
        };
        let zero = BlockPos::new(0, 0, 0);
        let bounds = held.bounds_at(zero);
        let [width, height, depth] = bounds.size();
        let largest = width.max(height).max(depth);
        checked_size(call, f64::from(largest - 1) / 2.0, DEFAULT_BRUSH_RADIUS)?;
        // A wall or an arch goes along its thin side.
        let (forward, thickness) = if depth <= width {
            (Direction::South, depth)
        } else {
            (Direction::East, width)
        };
        // Before anything is computed: a curve is little longer than the way from point to point.
        let ways = points.windows(2).map(|pair| {
            let [from, to] = [pair[0], pair[1]];
            u64::from(from.x.abs_diff(to.x))
                + u64::from(from.y.abs_diff(to.y))
                + u64::from(from.z.abs_diff(to.z))
        });
        let length = ways.sum::<u64>() + 1;
        let copies = usize::try_from(input.copies).ok().filter(|&n| n > 0);
        let count = copies.map_or(length / u64::from(thickness) + 1, |n| n as u64);
        call.check_volume(count.saturating_mul(bounds.volume()))?;

        let curve = bent(&points, Bend::default());
        let directions = directions(&curve);
        let states = &target.context.states;
        // One for each direction that comes up.
        let mut turns: Vec<Turn> = Vec::new();
        let mut boxes: Vec<BlockBox> = Vec::new();
        let mut all: Option<BlockBox> = None;
        let mut placed = Vec::new();
        for n in places(curve.len(), thickness as usize, copies) {
            let turn = turn_between(forward, directions[n]);
            let number = turns.iter().position(|&known| known == turn);
            let number = number.unwrap_or_else(|| {
                turns.push(turn);
                boxes.push(held.turned(turn).bounds_at(zero));
                turns.len() - 1
            });
            let [width, height, depth] = boxes[number].size();
            let reach = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
            // The middle on the curve, the lowest layer on top of it.
            let corner = curve[n].offset([-(reach(width) - 1) / 2, 1, -(reach(depth) - 1) / 2]);
            let far = corner.offset([reach(width) - 1, reach(height) - 1, reach(depth) - 1]);
            let own = BlockBox::new(corner, far);
            all = Some(all.map_or(own, |all| all.union(&own)));
            placed.push((number, corner));
        }
        let all = all.ok_or_else(|| Message::new("brush.points.too-few"))?;
        let region = call.inside(target.world.clone(), Arc::new(all))?;
        let tile = |turn: &Turn| {
            let filter = Filter {
                skipped: states.with_fact(Fact::Air).clone(),
                ..Filter::default()
            };
            held.turned(*turn).tile(states, filter)
        };
        let pieces = Pieces {
            tiles: turns.iter().map(tile).collect(),
            places: placed,
            bounds: region.shape.bounds(),
            shared: Arc::clone(&target.context.shared),
        };
        Ok((region, Operation::Block(Box::new(pieces))).into())
    },
)
.with_clipboard()
.with_points();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_stand_side_by_side_or_at_equal_distances() {
        assert_eq!(places(10, 3, None), [0, 3, 6, 9]);
        assert_eq!(places(11, 3, Some(3)), [0, 5, 10]);
        assert_eq!(places(11, 3, Some(1)), [5]);
        assert_eq!(places(2, 1, Some(5)), [0, 1]);
        let up = [[0, 0, 0], [0, 1, 0], [0, 2, 0]].map(|[x, y, z]| BlockPos::new(x, y, z));
        assert_eq!(directions(&up), [Direction::South; 3]);
        let west = [[0, 0, 0], [-1, 1, 0]].map(|[x, y, z]| BlockPos::new(x, y, z));
        assert_eq!(directions(&west), [Direction::West; 2]);
    }
}
