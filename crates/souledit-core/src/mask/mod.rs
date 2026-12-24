//! Masks: which blocks an edit may change.

mod fading;
mod grammar;
pub(crate) mod ground;
mod moved;
pub mod named;
mod neighbors;
mod plan;
mod states;

use std::fmt::Debug;

use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::common::shared::Failure;
use crate::op::Reach;
use crate::world::OldWorld;

pub use fading::Fading;
pub(crate) use grammar::mask;
pub use grammar::{parse, parse_plan, parse_with_biomes, suggest, suggest_with_biomes};
pub use plan::MaskPlan;
pub use states::States;

/// A condition on blocks of the old world, asked section by section and by several workers at
/// once.
pub trait Mask: Debug + Send + Sync {
    /// What it reads besides the section itself.
    fn reach(&self) -> Reach;

    /// Takes the blocks out of `set` that do not match. Only blocks in `set` need a look.
    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet);

    /// What went wrong in it, for a mask that limits any operation: one that reads no texts of its
    /// own does not look for that.
    fn failure(&self) -> Option<&Failure> {
        None
    }
}
