//! `/brush spline`: a smooth curve through all clicked points.

use souledit_core::common::shape::Path;
use souledit_core::pattern::Pattern;

use super::points::{draw, point};
use super::{Brush, binds, checked_size};
use crate::blocks::BlockPattern;
use crate::common::args::{Or, Required, Switch, arguments};
use crate::common::kind::SIZE;
use crate::common::message::Message;
use crate::limits::Limit;

arguments! {
    struct Input {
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
            return Ok(point(points, Message::new("brush.points.too-few")));
        }
        let path = (&points[..], radius, Path::curved as _);
        Ok(draw(call, target, path, input.hollow, input.pattern)?.into())
    },
)
.with_points();
