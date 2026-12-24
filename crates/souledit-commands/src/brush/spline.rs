//! `/brush spline`: a smooth curve through all clicked points.

use std::ops::ControlFlow;

use souledit_core::common::shape::Path;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Or, Required, Switch};
use soulkit::command::kind::SIZE;

use super::points::collect;
use super::{Brush, binds, checked_size};
use crate::blocks::BlockPattern;
use crate::paths::draw;
use crate::SoulEdit;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Or(SIZE, "0"),
        hollow: bool = Switch('h'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["spline"],
        "souledit.brush.spline",
        "brush.spline",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = checked_size(call, input.radius, 0.0)?;
        let points = match collect(call, target)? {
            ControlFlow::Break(stroked) => return Ok(stroked),
            ControlFlow::Continue(points) => points,
        };
        let path = (&points[..], radius, Path::curved as _);
        let place = (target.world.clone(), &target.context.shared);
        Ok(draw(call, place, path, input.hollow, input.pattern)?.into())
    },
)
.with_points();
