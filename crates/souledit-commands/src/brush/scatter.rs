//! `/brush scatter`: single blocks at random places of the surface around the target.

use std::sync::Arc;

use souledit_core::common::state::Fact;
use souledit_core::op::{Operation, Scatter};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Or, Required, Switch};
use soulkit::command::kind::{SIZE, Whole};

use super::shape::BrushShape;
use super::surface::exposed;
use super::{Brush, binds};
use crate::blocks::BlockPattern;
use crate::SoulEdit;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Or(SIZE, "5"),
        points: usize = Or(Whole(1_usize, 10_000), "5"),
        distance: f64 = Or(SIZE, "1"),
        on_top: bool = Switch('o'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["scatter"],
        "souledit.brush.scatter",
        "brush.scatter",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = BrushShape::Sphere.region(call, target, input.radius)?;
        let context = target.context;
        let air = context.states.with_fact(Fact::Air);
        let scatter = Scatter {
            shape: Arc::clone(&region.shape),
            mask: exposed(context)?,
            points: input.points,
            distance: input.distance,
            on_top: input.on_top.then(|| air.clone()),
            pattern: input.pattern,
            random: context.random(),
            shared: Arc::clone(&context.shared),
        };
        Ok((region, Operation::whole(scatter)).into())
    },
);
