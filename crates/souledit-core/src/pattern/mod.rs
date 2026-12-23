//! Patterns: what an edit puts where.

mod single;

pub use single::Single;

use std::fmt::Debug;

use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::op::Reach;
use crate::world::OldWorld;

/// A rule for the new content of blocks, asked section by section and by several workers at once.
/// Random choices depend only on seed and position.
pub trait Pattern: Debug + Send + Sync {
    /// What it reads besides the section itself.
    fn reach(&self) -> Reach;

    /// Puts states, block entities or biomes into `new` for the blocks of `set`, and nothing for
    /// others.
    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent);
}
