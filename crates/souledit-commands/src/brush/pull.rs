//! `/brush pull`: moves the surface around the target towards the player.

use std::sync::Arc;

use souledit_core::common::state::Fact;
use souledit_core::op::{Operation, Pull};
use soulkit::arguments;
use soulkit::command::Preset;
use soulkit::command::kind::SIZE;

use super::shape::BrushShape;
use super::{Brush, Target, binds};
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-pull-radius", "The radius of /brush pull."),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["pull"], "souledit.brush.pull", "brush.pull", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = BrushShape::Sphere.region(call, target, input.radius)?;
        // Farther, and blocks behind each other would change places.
        let strength = (input.radius / 4.0).max(1.0).min(input.radius * 0.65);
        let pull = Pull {
            shape: Arc::clone(&region.shape),
            center: target.at,
            radius: input.radius,
            by: Target::view(call).map(|way| -way * strength),
            with_data: target.context.states.with_fact(Fact::BlockEntity).clone(),
        };
        Ok((region, Operation::whole(pull)).into())
    },
)
.with_view();
