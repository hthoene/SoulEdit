//! `/brush set`: fills a shape around the target.

use std::sync::Arc;

use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Or, Required};
use soulkit::command::kind::SIZE;

use super::shape::{BrushShape, SHAPE};
use super::{Brush, binds};
use crate::blocks::BlockPattern;
use crate::SoulEdit;

arguments! {
    struct Input for SoulEdit {
        shape: BrushShape = Required(SHAPE),
        radius: f64 = Or(SIZE, "5"),
        pattern: Box<dyn Pattern> = Required(BlockPattern),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["set"], "souledit.brush.set", "brush.set", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = input.shape.region(call, target, input.radius)?;
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: None,
            pattern: input.pattern,
            shared: Arc::clone(&target.context.shared),
        };
        Ok((region, Operation::Block(Box::new(fill))).into())
    },
);
