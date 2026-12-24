//! `/brush splatter`: blots on the surface around the target, fewer towards the edge or grown from
//! random places.

use std::sync::Arc;

use souledit_core::mask::Fading;
use souledit_core::op::{Blots, Fill, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::{Choice, Decimal, SIZE, Whole};
use soulkit::command::{Optional, Or, Preset, Required};
use soulkit::message::Message;

use super::shape::BrushShape;
use super::surface::exposed;
use super::{Brush, binds};
use crate::blocks::BlockPattern;
use crate::SoulEdit;
use crate::sizes::within_brush;

/// The most blots of a click.
const MOST_SEEDS: f64 = 1_000.0;
/// The highest decay.
const MOST_DECAY: f64 = 10.0;

const TRUE_OR_FALSE: Choice<bool> =
    Choice(&[(&["true", "yes", "on"], true), (&["false", "no", "off"], false)]);

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-splatter-radius", "The radius of /brush splatter."),
        decay_or_seeds: f64 = Or(Decimal(0.0, MOST_SEEDS), "1"),
        recursion: Option<u32> = Optional(Whole(0_u32, 100)),
        solid: bool = Or(TRUE_OR_FALSE, "true"),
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
        let number = input.decay_or_seeds;
        if let Some(steps) = input.recursion {
            if number < 1.0 || number.fract() != 0.0 {
                return Err(Message::new("brush.splatter.seeds").arg(MOST_SEEDS.to_string()).into());
            }
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a whole number from 1 to 1,000"
            )]
            let seeds = number as usize;
            let blots = Blots {
                shape: Arc::clone(&region.shape),
                mask: exposed(target.context)?,
                seeds,
                steps,
                solid: input.solid,
                pattern: input.pattern,
                random: target.context.random(),
                shared: Arc::clone(&target.context.shared),
            };
            return Ok((region, Operation::whole(blots)).into());
        }
        if number > MOST_DECAY {
            let most = MOST_DECAY.to_string();
            return Err(Message::new("common.out-of-range").arg("0").arg(most).into());
        }
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: Some(exposed(target.context)?),
            pattern: input.pattern,
            shared: Arc::clone(&target.context.shared),
        };
        let fading = Fading {
            center: target.at,
            radius: input.radius,
            decay: number,
            most: 1.0,
            random: target.context.random(),
        };
        let operation = Operation::Block(Box::new(fill)).masked(Arc::new(fading));
        Ok((region, operation).into())
    },
);
