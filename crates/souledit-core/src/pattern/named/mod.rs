//! Patterns with a name or sign of their own. A new one is a file here and its name in this list.
//! One that picks from a list by a rule of its own needs only that rule, see
//! [`Pick`](super::choices::Pick).

use super::PatternPlan;

pub use biome::SetBiome;

crate::parse::named! {
    PatternPlan:
    existing,
    any_state,
    apply,
    biome,
    clipboard,
    mask,
    offset,
    spread,
    linear,
    linear3d,
    expression,
}
