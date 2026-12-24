//! `/brush stencil`: paints an image on the surface.

use std::sync::Arc;

use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;
use souledit_core::relief::Stencil;
use soulkit::arguments;
use soulkit::command::kind::{Decimal, SIZE};
use soulkit::command::{Optional, Or, Required, Switch};

use super::heights::print;
use super::image::Image;
use super::shape::BrushShape;
use super::surface::exposed;
use super::{Brush, ImageFrom, binds};
use crate::SoulEdit;
use crate::blocks::BlockPattern;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Or(SIZE, "5"),
        image: Option<ImageFrom> = Optional(Image),
        rotation: f64 = Or(Decimal(-360.0, 360.0), "360"),
        yscale: f64 = Or(Decimal(0.0, 1_000.0), "1"),
        only_white: bool = Switch('w'),
        at_random: bool = Switch('r'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["stencil"], "souledit.brush.stencil", "brush.stencil", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = BrushShape::Sphere.region(call, target, input.radius)?;
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: Some(exposed(target.context)?),
            pattern: input.pattern,
            shared: Arc::clone(&target.context.shared),
        };
        let stencil = Stencil {
            print: print(target, input.radius, input.rotation, input.at_random),
            side: target.side,
            strength: input.yscale,
            only_white: input.only_white,
            random: target.context.random(),
        };
        let operation = Operation::Block(Box::new(fill)).masked(Arc::new(stencil));
        Ok((region, operation).into())
    },
)
.with_files(|given, call| Input::read(given)?.image.map(|image| image.wanted(call)).transpose());
