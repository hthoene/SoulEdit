//! What `/butcher` and `/remove` have in common: entities in a column around the player.

use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{Cylinder, Shape};
use souledit_core::engine::End;
use souledit_core::op::{EntityFilter, Operation, Removal};
use soulkit::command::kind::Decimal;
use soulkit::message::{Message, Tone};

use crate::edit::{WORLD_EDGE, grouped, result, seconds};
use crate::limits::{Limit, UNLIMITED};
use crate::{Answer, Call, NewEdit, Outcome, Tell};

/// A radius, or -1 for all loaded chunks.
pub const RADIUS: Decimal = Decimal(-1.0, 30_000_000.0);

/// Removes the entities the filter takes from the bottom to the top of the world: around the
/// placement position, or with a negative radius in all loaded chunks. If there is a `bound` for
/// everybody, or for somebody whose radius is limited, that is as far as they may.
pub fn remove(
    call: &Call<'_>,
    (radius, bound): (f64, Option<f64>),
    filter: impl EntityFilter + 'static,
    done: &'static str,
) -> Answer {
    let world = call.world()?;
    let heights = call.host.heights(&world);
    let heights = heights.ok_or_else(|| Message::new("common.edit.world-gone").arg(&*world))?;
    let (low, high) = (*heights.start(), *heights.end());
    let most = call.limits().get(Limit::Radius);
    let shape: Arc<dyn Shape> = if radius < 0.0 && most == UNLIMITED && bound.is_none() {
        Arc::new(BlockBox::new(
            BlockPos::new(-WORLD_EDGE, low, -WORLD_EDGE),
            BlockPos::new(WORLD_EDGE - 1, high, WORLD_EDGE - 1),
        ))
    } else {
        #[allow(
            clippy::cast_precision_loss,
            reason = "no world is so large that it matters"
        )]
        let farthest = bound.unwrap_or(f64::INFINITY).min(most as f64);
        let radius = if radius < 0.0 { farthest } else { radius };
        call.check_radius(radius)?;
        if bound.is_some_and(|bound| radius > bound) {
            let what = Message::new("common.edit.radius-too-large");
            return Err(what
                .arg(radius.to_string())
                .arg(farthest.to_string())
                .into());
        }
        let at = call.placement(&world)?;
        let lowest = BlockPos { y: low, ..at };
        Arc::new(Cylinder::new(lowest, [radius; 2], high))
    };
    let region = call.inside(world, shape)?;
    call.may_wait(call.sender)?;
    let removal = Removal::new(Arc::clone(&region.shape), Arc::new(filter));
    let edit = call.unmasked_edit(region, Operation::nothing());
    let is_recorded = edit.recording.is_some();
    let tell = Tell::new(move |summary| {
        let mut lines = Vec::new();
        if summary.end != End::Done {
            lines.extend(result(summary));
        }
        if summary.end == End::Done || summary.entities > 0 {
            let line = Message::new(done).arg(grouped(summary.entities));
            lines.push(line.arg(seconds(summary.took_ns)));
        }
        if summary.left_out > 0 {
            let line = Message::new("utility.removing.left-out").arg(grouped(summary.left_out));
            lines.push(line.tone(Tone::Error));
        }
        if !is_recorded && summary.entities > 0 {
            lines.push(Message::new("common.edit.no-history").tone(Tone::Quiet));
        }
        lines
    });
    Ok(Outcome::Edit(NewEdit {
        entities: Some(Box::new(removal)),
        tell: Some(tell),
        ..edit
    }))
}
