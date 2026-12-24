//! `/brush deform`: moves the blocks around the target by a formula.

use souledit_core::expr::Space;
use soulkit::arguments;
use soulkit::command::kind::SIZE;
use soulkit::command::{Or, Preset, Required, Switch};
use soulkit::message::Message;

use super::shape::{BrushShape, SHAPE};
use super::{Brush, binds};
use crate::SoulEdit;
use crate::expression::Formula;
use crate::region::{VARIABLES, deforming};
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        world: bool = Switch('r'),
        placement: bool = Switch('o'),
        shape: BrushShape = Required(SHAPE),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-deform-radius", "The radius of /brush deform."),
        expression: String = Or(Formula(VARIABLES), "y-=1"),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["deform"], "souledit.brush.deform", "brush.deform", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = input.shape.region(call, target, input.radius)?;
        let space = match (input.world, input.placement) {
            (false, false) => Space::around(target.at),
            (true, false) => Space::WORLD,
            (false, true) => Space::around(call.placement(&target.world)?),
            (true, true) => return Err(Message::new("common.one-origin").into()),
        };
        let formula = (&*input.expression, space);
        let operation = deforming(call, &region, formula, target.context)?.into_operation();
        Ok((region, operation).into())
    },
);
