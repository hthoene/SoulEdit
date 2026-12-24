//! `/brush surface`: replaces the blocks around the target that touch air.

use std::sync::Arc;

use souledit_core::mask::Mask;
use souledit_core::op::{Fill, Operation};
use souledit_core::parse::Context;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Preset, Required};
use soulkit::command::kind::SIZE;
use soulkit::message::Message;

use super::shape::BrushShape;
use super::{Brush, binds};
use crate::blocks::BlockPattern;
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-surface-radius", "The radius of /brush surface."),
    }
}

/// The blocks with air on at least one side.
pub fn exposed(context: &Context) -> Result<Box<dyn Mask>, Message> {
    souledit_core::mask::parse("#surface", context).map_err(|error| error.kind.text().into())
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["surface"],
        "souledit.brush.surface",
        "brush.surface",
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
        Ok((region, Operation::Block(Box::new(fill))).into())
    },
);
