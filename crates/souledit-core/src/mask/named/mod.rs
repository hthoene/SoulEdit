//! Masks with a name or sign of their own. A new one is a file here and its name in this list.

use super::MaskPlan;

pub use biome::InBiomes;
pub(super) use region::Inside;

crate::parse::named! {
    MaskPlan:
    existing,
    air,
    solid,
    full_cube,
    liquid,
    surface,
    region,
    current_region,
    offset,
    same_kind,
    same_data,
    same_state,
    biome,
    with_state,
    random,
    expression,
}
