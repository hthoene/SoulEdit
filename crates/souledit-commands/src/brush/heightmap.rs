//! `/brush heightmap`: raises the terrain as high as an image is bright.

use soulkit::arguments;
use soulkit::command::kind::{Decimal, SIZE};
use soulkit::command::{Or, Preset, Required, Switch};

use super::heights::{Shaping, print, shape};
use super::image::Image;
use super::{Brush, ImageFrom, binds};
use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input for SoulEdit {
        image: ImageFrom = Required(Image),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-heightmap-radius", "The radius of /brush heightmap."),
        intensity: f64 = Or(Decimal(0.0, 1_000.0), "5"),
        erase: bool = Switch('e'),
        flatten: bool = Switch('f'),
        randomize: bool = Switch('r'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["heightmap"], "souledit.brush.heightmap", "brush.heightmap", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let shaping = Shaping {
            radius: input.radius,
            height: input.intensity,
            layers: false,
            smooth: false,
        };
        let print = print(target, input.radius, 0.0, false);
        let mut by = if input.erase { -input.intensity } else { input.intensity };
        if input.randomize {
            by *= 0.75 + target.chance(2) / 2.0;
        }
        let level = f64::from(target.at.y);
        shape(call, target, shaping, move |x, z, height| {
            let by = by * print.from_above(x, z);
            let goal = match (input.flatten, input.erase) {
                (false, _) => height + by,
                // Only up or down to there.
                (true, false) => height.max(level + by),
                (true, true) => height.min(level + by),
            };
            (by != 0.0).then_some(goal)
        })
    },
)
.with_files(|given, call| Input::read(given)?.image.wanted(call).map(Some));
