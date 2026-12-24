//! `/brush splatter`: blots on the surface around the target, fewer towards the edge.

use std::sync::Arc;

use souledit_core::mask::Fading;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Or, Preset, Required};
use soulkit::command::kind::{Decimal, SIZE};

use super::shape::BrushShape;
use super::surface::exposed;
use super::{Brush, binds};
use crate::blocks::BlockPattern;
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-splatter-radius", "The radius of /brush splatter."),
        decay: f64 = Or(Decimal(0.0, 10.0), "1"),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["splatter", "splat"],
        "souledit.brush.splatter",
        "brush.splatter",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = BrushShape::Sphere.region(call, target, input.radius)?;
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: Some(exposed(target.context)?),
            pattern: input.pattern,
            shared: Arc::clone(&target.context.shared),
        };
        let fading = Fading {
            center: target.at,
            radius: input.radius,
            decay: input.decay,
            most: 1.0,
            random: target.context.random(),
        };
        let operation = Operation::Block(Box::new(fill)).masked(Arc::new(fading));
        Ok((region, operation).into())
    },
);
