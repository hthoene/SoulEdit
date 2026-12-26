//! Patterns: what an edit puts where.

mod block;
mod change;
pub(crate) mod choices;
mod drawn;
pub(crate) mod gather;
mod grammar;
pub mod named;
mod noise;
mod plan;
mod recolor;
pub(crate) mod scattered;
mod single;

use std::fmt::Debug;

use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::StateId;
use crate::op::Reach;
use crate::world::OldWorld;

pub use change::Change;
pub use drawn::{Drawing, Drawn, NoDrawing};
pub(crate) use grammar::{elsewhere, pattern, share, shares};
pub use grammar::{parse, suggest};
pub use plan::PatternPlan;
pub use single::Single;

/// A rule for the new content of blocks, asked section by section and by several workers at once.
/// Random choices depend only on seed and position.
pub trait Pattern: Debug + Send + Sync {
    /// What it reads besides the section itself.
    fn reach(&self) -> Reach;

    /// Puts states, block entities or biomes into `new` for the blocks of `set`, and nothing for
    /// others. A block that gets nothing stays as it is.
    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent);

    /// The state it puts everywhere, if it is always the same one.
    fn only_state(&self) -> Option<StateId> {
        None
    }
}
