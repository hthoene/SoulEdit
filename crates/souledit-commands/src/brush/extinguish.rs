//! `/brush extinguish`: puts out the fire around the target.

use std::sync::Arc;

use souledit_core::common::state::{StateSet, StateTable};
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Single;
use soulkit::arguments;
use soulkit::command::Or;
use soulkit::command::kind::SIZE;

use super::shape::BrushShape;
use super::{Brush, binds};
use crate::clipboard::air;
use crate::SoulEdit;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Or(SIZE, "5"),
    }
}

/// Fire of both kinds.
fn fire(table: &StateTable) -> StateSet {
    let blocks = ["minecraft:fire", "minecraft:soul_fire"].map(|name| table.find(name));
    let numbers = blocks
        .into_iter()
        .flatten()
        .flat_map(|block| table.block(block).states());
    numbers.filter_map(|number| table.state(number)).collect()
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
            mask: Some(MaskPlan::states(fire(states)).into_mask(states)),
            pattern: Box::new(Single(air(states)?)),
            shared: Arc::clone(&target.context.shared),
        };
        Ok((region, Operation::Block(Box::new(fill))).into())
    },
);
