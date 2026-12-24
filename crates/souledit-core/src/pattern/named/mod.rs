//! Patterns with a name or sign of their own. A new one is a file here and its name in this list.
//! One that picks from a list by a rule of its own needs only that rule, see `choices::Pick`, one
//! that changes colours only the colour it wants, see `recolor`.

use super::PatternPlan;

pub(super) use apply::as_kind;
pub use biome::SetBiome;
pub(crate) use linear::{in_turn, repeats};
pub(crate) use linear3d::{SCALES, striped};

crate::parse::named! {
    PatternPlan:
    existing,
    any_state,
    apply,
    biome,
    clipboard,
    full_copy,
    all,
    mask,
    offset,
    spread,
    surface_spread,
    solid_spread,
    linear,
    linear2d,
    linear3d,
    simplex,
    perlin,
    voronoi,
    ridged,
    expression,
    relative,
    without_x,
    without_y,
    without_z,
    buffer,
    buffer2d,
    color,
    lighten,
    darken,
    saturate,
    desaturate,
    average_color,
    angle_color,
}
