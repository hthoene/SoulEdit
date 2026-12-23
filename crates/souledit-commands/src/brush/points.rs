//! Brushes that need several clicks.

use std::sync::Arc;

use souledit_core::common::pos::BlockPos;
use souledit_core::common::shape::{Path, Shape, Shell};
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;

use super::{Stroked, Target};
use crate::common::message::Message;
use crate::edit::Region;
use crate::session::Points;
use crate::{Call, Failure};

/// Notes the points of the brush on an item.
pub fn remember(call: &Call<'_>, item: &str, points: Points) {
    let is_new = |known: &Points| *known != points;
    let is_changed = call.session.with(|session| {
        let binding = session.bindings.get(item);
        binding.is_some_and(|binding| is_new(&binding.points))
    });
    if is_changed {
        call.session.change(|session| {
            if let Some(binding) = session.bindings.get_mut(item) {
                binding.points = points;
            }
        });
    }
}

/// A click that only sets a point.
pub const fn point(points: Vec<BlockPos>, told: Message) -> Stroked {
    Stroked {
        edit: None,
        entities: None,
        points,
        told: Some(told),
    }
}

/// How a path goes through its points.
pub type Way = fn(&[BlockPos], f64) -> Option<Path>;

/// Draws a path through points.
pub fn draw(
    call: &Call<'_>,
    target: &Target<'_>,
    (points, radius, way): (&[BlockPos], f64, Way),
    hollow: bool,
    pattern: Box<dyn Pattern>,
) -> Result<(Region, Operation), Failure> {
    // What it may cover at most is known before anything is computed. A curve is little longer
    // than the way from point to point.
    let length = points.windows(2).map(|pair| {
        let [from, to] = [pair[0], pair[1]];
        let ways = [
            from.x.abs_diff(to.x),
            from.y.abs_diff(to.y),
            from.z.abs_diff(to.z),
        ];
        ways.into_iter().map(u64::from).max().unwrap_or(0)
    });
    let length = length.sum::<u64>() + 1;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a cast to a smaller number stops at its limits"
    )]
    let width = (radius * 2.0) as u64 + 1;
    call.check_volume(length.saturating_mul(width.saturating_mul(width)))?;
    let path = way(points, radius).ok_or_else(|| Message::new("brush.points.too-few"))?;
    let mut shape: Arc<dyn Shape> = Arc::new(path);
    if hollow {
        shape = Arc::new(Shell::closed(shape));
    }
    let region = call.inside(target.world.clone(), shape)?;
    let fill = Fill {
        shape: Arc::clone(&region.shape),
        mask: None,
        pattern,
        shared: Arc::clone(&target.context.shared),
    };
    Ok((region, Operation::Block(Box::new(fill))))
}
