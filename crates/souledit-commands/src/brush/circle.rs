//! `/brush circle`: a disc around the target at right angles to the view.

use std::sync::Arc;

use souledit_core::common::shape::{Disc};
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::SIZE;
use soulkit::command::{Preset, Required};

use super::shape::RADIUS;
use super::{Brush, Target, binds, checked_size};
use crate::SoulEdit;
use crate::blocks::BlockPattern;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-circle-radius", "The radius of /brush circle."),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["circle"], "souledit.brush.circle", "brush.circle", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = checked_size(call, input.radius, RADIUS)?;
        let disc = Disc::new(target.at, radius, Target::view(call));
        let region = call.region_of(target.world.clone(), Arc::new(disc))?;
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: None,
            pattern: input.pattern,
            shared: Arc::clone(&target.context.shared),
        };
        Ok((region, Operation::Block(Box::new(fill))).into())
    },
)
.with_view();
