//! `/brush recursive`: replaces the blocks connected to the target and of its kind.

use std::sync::Arc;

use souledit_core::common::state::{Block, StateSet};
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Connected, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::SIZE;
use soulkit::command::{Ignored, Preset, Required};

use super::shape::BrushShape;
use super::{Brush, binds};
use crate::SoulEdit;
use crate::blocks::BlockPattern;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-recursive-radius", "The radius of /brush recursive."),
        _depth_first: () = Ignored('d'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["recursive"], "souledit.brush.recursive", "brush.recursive", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = BrushShape::Sphere.region(call, target, input.radius)?;
        let states = &target.context.states;
        let kind = || {
            let block = target.context.clicked.and_then(|state| states.block_of(state));
            let numbers = block.into_iter().flat_map(Block::states);
            let kind: StateSet = numbers.filter_map(|number| states.state(number)).collect();
            MaskPlan::states(kind).into_mask(states).into()
        };
        let connected = Connected {
            shape: Arc::clone(&region.shape),
            from: target.at,
            mask: target.mask.clone().unwrap_or_else(kind),
            pattern: input.pattern,
            shared: Arc::clone(&target.context.shared),
        };
        Ok((region, Operation::whole(connected)).into())
    },
);
