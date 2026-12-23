//! `/brush blendball`: turns each block around the target into the most frequent one beside it.

use std::sync::Arc;

use souledit_core::common::state::Fact;
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Blend, Operation};

use super::shape::BrushShape;
use super::{Brush, binds};
use crate::blocks::BlockMask;
use crate::common::args::{Or, Setting, Switch, arguments};
use crate::common::kind::{SIZE, Whole};

arguments! {
    struct Input {
        radius: f64 = Or(SIZE, "5"),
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
            operation = operation.masked(mask.into_mask(states));
        }
        Ok((region, operation).into())
    },
);
