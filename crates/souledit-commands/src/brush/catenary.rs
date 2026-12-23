//! `/brush catenary`: a rope that hangs between two clicks.

use souledit_core::common::shape::{Path, hanging};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::{Decimal, SIZE};
use soulkit::command::{Or, Required, Switch};
use soulkit::message::Message;

use super::points::point;
use super::{Brush, Stroked, binds, checked_size};
use crate::SoulEdit;
use crate::blocks::BlockPattern;
use crate::paths::draw;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        slack: f64 = Or(Decimal(1.0, 100.0), "1.2"),
        radius: f64 = Or(SIZE, "0"),
        hollow: bool = Switch('h'),
        goes_on: bool = Switch('s'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["catenary"], "souledit.brush.catenary", "brush.catenary", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = checked_size(call, input.radius, 0.0)?;
        let Some(&start) = target.points.last() else {
            let told = Message::new("brush.line.started");
            return Ok(point(vec![target.at], told));
        };
        let corners = hanging(start, target.at, input.slack);
        let path = (&corners[..], radius, Path::straight as _);
        let place = (target.world.clone(), &target.context.shared);
        let mut stroked = Stroked::from(draw(call, place, path, input.hollow, input.pattern)?);
        if input.goes_on {
            stroked.points = vec![target.at];
        }
        Ok(stroked)
    },
)
.with_points();
