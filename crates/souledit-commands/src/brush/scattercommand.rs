//! `/brush scattercommand`: runs commands at random places of the surface, as the player.

use std::cell::Cell;

use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::Fact;
use soulkit::arguments;
use soulkit::command::kind::{CommandLine, SIZE, Whole};
use soulkit::command::{Or, Required};
use soulkit::message::Message;

use super::command::at_each;
use super::shape::RADIUS;
use super::{Brush, Stroked, Target, binds, checked_size, whole};
use crate::{Call, SoulEdit};

/// The most blocks that are looked at in the world for the places of a click.
const MOST_LOOKED_AT: u32 = 6_000;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Required(SIZE),
        points: usize = Required(Whole(1_usize, 1_000)),
        command_radius: f64 = Or(SIZE, "1"),
        commands: String = Required(CommandLine),
    }
}

/// Blocks with air above them in random columns around the target, no two closer than `apart`.
fn places(
    call: &Call<'_>,
    target: &Target<'_>,
    (radius, apart): (f64, f64),
    count: usize,
) -> Vec<BlockPos> {
    let air = target.context.states.with_fact(Fact::Air);
    let left = Cell::new(MOST_LOOKED_AT);
    let is_air = |at: BlockPos| {
        left.set(left.get().saturating_sub(1));
        call.host.state(at).map(|state| air.contains(state))
    };
    let is_surface = |at: &BlockPos| {
        is_air(*at) == Some(false) && is_air(at.offset([0, 1, 0])) == Some(true)
    };
    let by = i32::try_from(whole(radius)).unwrap_or(i32::MAX);
    let mut found: Vec<BlockPos> = Vec::new();
    let mut salt = 0;
    while found.len() < count && left.get() > 0 {
        salt += 1;
        let [angle, far] = [salt * 2, salt * 2 + 1].map(|n| target.chance(n));
        let (sin, cos) = (angle * std::f64::consts::TAU).sin_cos();
        // The root, so that there are as many everywhere.
        let far = far.sqrt() * radius;
        #[allow(clippy::cast_possible_truncation, reason = "within the radius")]
        let [x, z] = [far * cos, far * sin].map(|n| n.round() as i32);
        // The surface that is closest to the height of the target.
        let mut heights = (0..=by).flat_map(|y| [y, -y - 1]).filter(|&y| y >= -by);
        let place = heights.by_ref().map(|y| target.at.offset([x, y, z]));
        let mut place = place.take_while(|_| left.get() > 0);
        let Some(place) = place.find(is_surface) else {
            continue;
        };
        let is_far = |other: &BlockPos| {
            let [x, y, z] = [place.x - other.x, place.y - other.y, place.z - other.z];
            f64::from(x).hypot(f64::from(y)).hypot(f64::from(z)) >= apart
        };
        if found.iter().all(is_far) {
            found.push(place);
        }
        // Where there is no room for more, it ends as well.
        left.set(left.get().saturating_sub(1));
    }
    found
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["scattercommand", "scmd", "scattercmd"],
        "souledit.brush.scattercommand",
        "brush.scattercommand",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = checked_size(call, input.radius, RADIUS)?;
        let size = checked_size(call, input.command_radius, RADIUS)?;
        if target.grip.is_none() {
            // It is only tried out, with as many places as there can be.
            let points = vec![target.at; input.points];
            return at_each(call, (&target.world, &points), size, &input.commands);
        }
        let points = places(call, target, (radius, size.max(1.0)), input.points);
        if points.is_empty() {
            return Ok(Stroked {
                told: Some(Message::new("brush.scattercommand.nothing")),
                ..Stroked::default()
            });
        }
        at_each(call, (&target.world, &points), size, &input.commands)
    },
);
