//! Brushes that need several clicks.

use std::ops::ControlFlow;

use souledit_core::common::pos::BlockPos;
use soulkit::message::{Message, Tone};

use super::{Stroked, Target};
use crate::limits::Limit;
use crate::session::{Grip, Points};
use crate::{Call, Failure};

/// Notes the points of the brush on an item.
pub fn remember(call: &Call<'_>, grip: &Grip, points: Points) {
    let is_new = |known: &Points| *known != points;
    let is_changed = call.session.with(|session| {
        let binding = session.brush(grip);
        binding.is_some_and(|binding| is_new(&binding.points))
    });
    if is_changed {
        call.session.change(|session| {
            if let Some(binding) = session.brush_mut(grip) {
                binding.points = points;
            }
        });
    }
}

/// A click that only sets a point.
pub fn point(points: Vec<BlockPos>, told: Message) -> Stroked {
    Stroked {
        points,
        told: Some(told),
        ..Stroked::default()
    }
}

/// A click of a brush that draws through many points: it adds one, or with the last one again
/// answers all of them.
pub fn collect(
    call: &Call<'_>,
    target: &Target<'_>,
) -> Result<ControlFlow<Stroked, Vec<BlockPos>>, Failure> {
    let mut points = target.points.to_vec();
    if points.last() != Some(&target.at) {
        let most = call.limits().get(Limit::Points);
        if points.len() as u64 >= most {
            return Err(Message::new("brush.spline.too-many").arg(most).into());
        }
        points.push(target.at);
        let told = Message::new("brush.spline.point").arg(points.len());
        return Ok(ControlFlow::Break(point(points, told)));
    }
    if points.len() < 2 {
        let told = Message::new("brush.points.too-few").tone(Tone::Error);
        return Ok(ControlFlow::Break(point(points, told)));
    }
    Ok(ControlFlow::Continue(points))
}
