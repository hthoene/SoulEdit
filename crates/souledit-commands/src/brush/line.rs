//! `/brush line`: a straight line from one click to the next.

use souledit_core::common::pos::BlockPos;
use souledit_core::common::shape::Path;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Or, Required, Switch};
use soulkit::command::kind::SIZE;
use soulkit::message::Message;

use super::points::point;
use super::{Brush, binds, checked_size};
use crate::blocks::BlockPattern;
use crate::paths::draw;
use crate::SoulEdit;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Or(SIZE, "0"),
        hollow: bool = Switch('h'),
        goes_on: bool = Switch('s'),
        level: bool = Switch('f'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["line"],
        "souledit.brush.line",
        "brush.line",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = checked_size(call, input.radius, 0.0)?;
        let Some(&start) = target.points.last() else {
            let told = Message::new("brush.line.started");
            return Ok(point(vec![target.at], told));
        };
        let end = BlockPos {
            y: if input.level { start.y } else { target.at.y },
            ..target.at
        };
        let path = (&[start, end][..], radius, Path::straight as _);
        let place = (target.world.clone(), &target.context.shared);
        let mut stroked =
            super::Stroked::from(draw(call, place, path, input.hollow, input.pattern)?);
        if input.goes_on {
            stroked.points = vec![end];
        }
        Ok(stroked)
    },
)
.with_points();
