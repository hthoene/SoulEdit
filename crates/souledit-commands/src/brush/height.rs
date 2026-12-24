//! `/brush height`: raises the terrain to a hill or lowers it.

use soulkit::arguments;
use soulkit::command::kind::{Decimal, SIZE};
use soulkit::command::{Optional, Or, Preset, Switch};

use super::heights::{Shaping, distance, print, shape};
use super::image::Image;
use super::{Brush, ImageFrom, binds};
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input for SoulEdit {
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-height-radius", "The radius of /brush height."),
        yscale: f64 = Or(Decimal(-1_000.0, 1_000.0), "1"),
        image: Option<ImageFrom> = Optional(Image),
        rotation: f64 = Or(Decimal(-360.0, 360.0), "0"),
        layers: bool = Switch('l'),
        at_random: bool = Switch('r'),
        rough: bool = Switch('s'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["height"], "souledit.brush.height", "brush.height", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let by = input.radius * input.yscale;
        let shaping = Shaping {
            radius: input.radius,
            height: by.abs(),
            layers: input.layers,
            smooth: !input.rough,
        };
        let print = print(target, input.radius, input.rotation, input.at_random);
        let distance = distance(target, input.radius);
        let has_image = input.image.is_some();
        shape(call, target, shaping, move |x, z, height| {
            let share = if has_image {
                print.from_above(x, z)
            } else {
                // Round at the top and level at the foot.
                (1.0 - distance(x, z).powi(2)).max(0.0).powi(2)
            };
            (share > 0.0).then_some(height + by * share)
        })
    },
)
.with_files(|given, call| Input::read(given)?.image.map(|image| image.wanted(call)).transpose());
