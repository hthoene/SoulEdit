//! Masks: which blocks an edit may change.

mod states;

pub use states::States;

use std::fmt::Debug;

use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::op::Reach;
use crate::world::OldWorld;

/// A condition on blocks of the old world, asked section by section and by several workers at
/// once.
pub trait Mask: Debug + Send + Sync {
    /// What it reads besides the section itself.
    fn reach(&self) -> Reach;

    /// Takes the blocks out of `set` that do not match. Only blocks in `set` need a look.
    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet);
}
