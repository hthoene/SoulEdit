//! `/brush forest`: lets trees grow around the target.

use std::sync::Arc;

use souledit_core::op::Operation;
use soulkit::arguments;
use soulkit::command::{Or, Required};
use soulkit::command::kind::{Decimal, SIZE};

use super::shape::{BrushShape, SHAPE};
use super::{Brush, binds};
use crate::trees::{OneTree, Tree};
use crate::SoulEdit;

arguments! {
    struct Input for SoulEdit {
        shape: BrushShape = Required(SHAPE),
        radius: f64 = Or(SIZE, "5"),
        density: f64 = Or(Decimal(0.0, 100.0), "20"),
        tree: Tree = Required(OneTree),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["forest"],
        "souledit.brush.forest",
        "brush.forest",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = input.shape.region(call, target, input.radius)?;
        let forest = input.tree.forest(
            Arc::clone(&region.shape),
            input.density,
            target.at,
            target.context,
            call.host.trees(),
        )?;
        Ok((region, Operation::placement(forest)).into())
    },
);
