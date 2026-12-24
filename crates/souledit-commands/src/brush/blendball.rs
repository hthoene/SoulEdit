//! `/brush blendball`: turns each block around the target into the most frequent one beside it.

use std::sync::Arc;

use souledit_core::common::state::Fact;
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Blend, Operation};
use soulkit::arguments;
use soulkit::command::{Or, Preset, Setting, Switch};
use soulkit::command::kind::{SIZE, Whole};

use super::shape::BrushShape;
use super::{Brush, binds};
use crate::blocks::BlockMask;
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-blendball-radius", "The radius of /brush blendball."),
        difference: u32 = Or(Whole(0_u32, 26), "1"),
        only_air: bool = Switch('a'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["blendball"],
        "souledit.brush.blendball",
        "brush.blendball",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = BrushShape::Sphere.region(call, target, input.radius)?;
        let states = &target.context.states;
        let blend = Blend {
            shape: Arc::clone(&region.shape),
            lead: input.difference,
            air: input.only_air.then(|| states.with_fact(Fact::Air).clone()),
        };
        let mut operation = Operation::Block(Box::new(blend));
        if let Some(mask) = input.mask {
            operation = operation.masked(mask.into_mask(states).into());
        }
        Ok((region, operation).into())
    },
);
