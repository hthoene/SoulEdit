//! `/brush extinguish`: puts out the fire around the target.

use std::sync::Arc;

use souledit_core::mask::MaskPlan;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Single;
use soulkit::arguments;
use soulkit::command::Preset;
use soulkit::command::kind::SIZE;

use super::shape::BrushShape;
use super::{Brush, binds};
use crate::blocks::{FIRE, states_of};
use crate::clipboard::air;
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-extinguish-radius", "The radius of /brush extinguish."),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["extinguish", "ex"],
        "souledit.brush.extinguish",
        "brush.extinguish",
        Input::PARAMS,
    ),
    |given, call, target| {
        let radius = Input::read(given)?.radius;
        let region = BrushShape::Sphere.region(call, target, radius)?;
        let states = &target.context.states;
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: Some(MaskPlan::states(states_of(states, &FIRE)).into_mask(states)),
            pattern: Box::new(Single(air(states)?)),
            shared: Arc::clone(&target.context.shared),
        };
        Ok((region, Operation::Block(Box::new(fill))).into())
    },
);
