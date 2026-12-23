//! `//fill`: fills a hole from the top.

use std::slice;
use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::common::shape::{Ellipsoid, Shape};
use souledit_core::common::state::{Axis, Direction, Fact};
use souledit_core::mask::MaskPlan;
use souledit_core::op::Steps;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::direction::Direction as Heading;
use soulkit::command::{Or, Required};
use soulkit::command::kind::{Diagonals, OneDirection, SIZE};
use soulkit::message::Message;

use super::connected::Connected;
use super::nearby::{LENGTH, Place};
use crate::blocks::BlockPattern;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Required(SIZE),
        depth: u32 = Or(LENGTH, "1"),
        direction: Heading = Or(OneDirection(Diagonals::No), "down"),
    }
}

/// The steps within a layer across an axis.
const fn across(axis: Axis) -> &'static [Direction] {
    use Direction::{Down, East, North, South, Up, West};
    match axis {
        Axis::X => &[Up, Down, North, South],
        Axis::Y => &[North, South, East, West],
        Axis::Z => &[Up, Down, East, West],
    }
}

pub const COMMAND: Command = Command::with(&["/fill"], "souledit.utility.fill", |given, call| {
    let input = Input::read(given)?;
    let place = Place::of(call)?;
    call.check_radius(input.radius)?;
    let ways = Direction::ALL.iter();
    let way = ways.clone().find(|way| way.offset() == input.direction.step());
    let way = way.ok_or_else(|| Message::new("common.no-diagonal"))?;
    // The first layer lies across the direction.
    let mut radii = [input.radius; 3];
    radii[way.axis() as usize] = 0.0;
    let layer = Ellipsoid::new(place.at, radii);
    let last = i32::try_from(input.depth - 1).unwrap_or(i32::MAX);
    let to = way.offset().map(|step| step.saturating_mul(last));
    let bounds = layer.bounds();
    let within = bounds.union(&BlockBox::new(bounds.min().offset(to), bounds.max().offset(to)));

    let air = || MaskPlan::states(place.context.states.with_fact(Fact::Air).clone());
    let in_layer = MaskPlan::inside(Arc::new(layer));
    Connected {
        start: Arc::new(BlockBox::new(place.at, place.at)),
        within: Arc::new(within),
        through: MaskPlan::all(vec![air(), in_layer], &place.context.states),
        steps: Steps::Sides(across(way.axis())),
        further: Some((Steps::Sides(slice::from_ref(way)), air())),
        mask: None,
        pattern: input.pattern,
        nothing: "utility.fill.nothing",
    }
    .edit(&place)
})
.text("utility.fill")
.takes(Input::PARAMS);
