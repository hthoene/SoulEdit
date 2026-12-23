//! Lines and curves through points, for brushes and for the points of a selection.

use std::sync::Arc;

use souledit_core::common::pos::BlockPos;
use souledit_core::common::shape::{Path, Shape, Shell};
use souledit_core::common::shared::Shared;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;
use soulkit::message::Message;

use crate::edit::Region;
use crate::{Call, Failure};

/// How a path goes through its points.
pub type Way = fn(&[BlockPos], f64) -> Option<Path>;

/// Draws a path through points in a world. `shared` is that of the context the pattern was read
/// with.
pub fn draw(
    call: &Call<'_>,
    (world, shared): (String, &Arc<Shared>),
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
    let region = call.inside(world, shape)?;
    let fill = Fill {
        shape: Arc::clone(&region.shape),
        mask: None,
        pattern,
        shared: Arc::clone(shared),
    };
    Ok((region, Operation::Block(Box::new(fill))))
}
