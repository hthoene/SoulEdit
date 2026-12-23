//! `/brush spline`: a smooth curve through all clicked points.

use souledit_core::common::shape::Path;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Or, Required, Switch};
use soulkit::command::kind::SIZE;
use soulkit::message::{Message, Tone};

use super::points::point;
use super::{Brush, binds, checked_size};
use crate::blocks::BlockPattern;
use crate::limits::Limit;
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
        let mut points = target.points.to_vec();
        if points.last() != Some(&target.at) {
            let most = call.limits().get(Limit::Points);
            if points.len() as u64 >= most {
                return Err(Message::new("brush.spline.too-many").arg(most).into());
            }
            points.push(target.at);
            let told = Message::new("brush.spline.point").arg(points.len());
            return Ok(point(points, told));
        }
        if points.len() < 2 {
            return Ok(point(points, Message::new("brush.points.too-few").tone(Tone::Error)));
        }
        let path = (&points[..], radius, Path::curved as _);
        let place = (target.world.clone(), &target.context.shared);
        Ok(draw(call, place, path, input.hollow, input.pattern)?.into())
    },
)
.with_points();
