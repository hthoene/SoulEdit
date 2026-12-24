//! `/brush surfacespline`: a curve through all clicked points that follows the ground.

use std::ops::ControlFlow;
use std::sync::Arc;

use souledit_core::common::shape::{Bend, bent};
use souledit_core::common::state::Fact;
use souledit_core::op::{ColumnOperation, Drape, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::{Decimal, SIZE};
use soulkit::command::{Or, Required};
use soulkit::message::Message;

use super::points::collect;
use super::{Brush, binds, checked_size, whole};
use crate::SoulEdit;
use crate::blocks::BlockPattern;

/// How the curve bends.
const BEND: Decimal = Decimal(-1.0, 1.0);

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Or(SIZE, "0"),
        tension: f64 = Or(BEND, "0"),
        bias: f64 = Or(BEND, "0"),
        continuity: f64 = Or(BEND, "0"),
        quality: f64 = Or(SIZE, "10"),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["surfacespline", "sspl"], "souledit.brush.surfacespline", "brush.surfacespline", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        // The curve never has gaps, so there is nothing to choose.
        let _ = input.quality;
        let radius = checked_size(call, input.radius, 0.0)?;
        let points = match collect(call, target)? {
            ControlFlow::Break(stroked) => return Ok(stroked),
            ControlFlow::Continue(points) => points,
        };
        // Before anything is computed: a curve is little longer than the way from point to point.
        let length = points.windows(2).map(|pair| {
            let [from, to] = [pair[0], pair[1]];
            u64::from(from.x.abs_diff(to.x)) + u64::from(from.z.abs_diff(to.z))
        });
        let width = u64::from(whole(radius)) * 2 + 1;
        call.check_volume(length.sum::<u64>().saturating_mul(width))?;
        let heights = call.host.heights(&target.world);
        let heights = heights
            .ok_or_else(|| Message::new("common.edit.world-gone").arg(target.world.clone()))?;
        let bend = Bend {
            tension: input.tension,
            bias: input.bias,
            continuity: input.continuity,
        };
        let drape = Drape::new(
            &bent(&points, bend),
            radius,
            (*heights.start(), *heights.end()),
            target.context.states.with_fact(Fact::Solid).clone(),
            (input.pattern, Arc::clone(&target.context.shared)),
        );
        let drape = drape.ok_or_else(|| Message::new("brush.points.too-few"))?;
        let region = call.inside(target.world.clone(), Arc::new(drape.bounds()))?;
        Ok((region, Operation::Column(Box::new(drape))).into())
    },
)
.with_points();
