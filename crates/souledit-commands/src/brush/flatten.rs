//! `/brush flatten`: brings the terrain to the height of the target, less towards the edge.

use soulkit::arguments;
use soulkit::command::kind::{Decimal, SIZE};
use soulkit::command::{Ignored, Optional, Or, Preset, Switch};

use super::heights::{Shaping, distance, print, shape};
use super::image::Image;
use super::{Brush, ImageFrom, Reader, Stroked, Target, binds};
use crate::{Call, Failure, SoulEdit};
use crate::sizes::within_brush;

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    pub struct Input for SoulEdit {
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-flatten-radius", "The radius of /brush flatten."),
        image: Option<ImageFrom> = Optional(Image),
        rotation: f64 = Or(Decimal(-360.0, 360.0), "0"),
        yscale: f64 = Or(Decimal(0.0, 1_000.0), "1"),
        at_random: bool = Switch('r'),
        layers: bool = Switch('l'),
        rough: bool = Switch('s'),
        _held: () = Ignored('h'),
    }
}

impl Input {
    /// What has to be read for the image.
    pub fn wanted(
        given: &mut Reader<'_>,
        call: &Call<'_>,
    ) -> Result<Option<super::Wanted>, Failure> {
        let image = Self::read(given)?.image;
        image.map(|image| image.wanted(call)).transpose()
    }
}

/// Brings the ground to the height of the target. `edge` answers how much of the way for a
/// distance, 1 being the radius.
pub fn level(
    given: &mut Reader<'_>,
    call: &Call<'_>,
    target: &Target<'_>,
    edge: fn(f64) -> f64,
) -> Result<Stroked, Failure> {
    let input = Input::read(given)?;
    let shaping = Shaping {
        radius: input.radius,
        height: 0.0,
        layers: input.layers,
        smooth: !input.rough,
    };
    let print = print(target, input.radius, input.rotation, input.at_random);
    let distance = distance(target, input.radius);
    let (level, strength) = (f64::from(target.at.y), input.yscale);
    shape(call, target, shaping, move |x, z, height| {
        let share = edge(distance(x, z)) * print.from_above(x, z) * strength;
        let share = share.min(1.0);
        (share > 0.0).then_some(height + (level - height) * share)
    })
}

pub const BRUSH: Brush = Brush::new(
    binds(&["flatten"], "souledit.brush.flatten", "brush.flatten", Input::PARAMS),
    |given, call, target| {
        level(given, call, target, |distance| {
            // All of the way in the inner half.
            let rest = ((1.0 - distance) * 2.0).clamp(0.0, 1.0);
            rest * rest * (3.0 - 2.0 * rest)
        })
    },
)
.with_files(Input::wanted);
