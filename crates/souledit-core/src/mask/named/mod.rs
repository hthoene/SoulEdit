//! Masks with a name or sign of their own. A new one is a file here and its name in this list.

use super::MaskPlan;

pub use biome::InBiomes;
pub(super) use region::Inside;
pub(crate) use surface::near_air;

crate::parse::named! {
    MaskPlan:
    existing,
    air,
    solid,
    full_cube,
    liquid,
    surface,
    wall,
    region,
    current_region,
    clipboard,
    offset,
    same_kind,
    same_data,
    same_state,
    biome,
    with_state,
    random,
    simplex,
    light,
    sky_light,
    block_light,
    has_light,
    no_light,
    brightness,
    opacity,
    distance,
    x_axis,
    y_axis,
    z_axis,
    slope,
    surface_angle,
    expression,
}
