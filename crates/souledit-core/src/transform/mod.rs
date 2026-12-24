//! Transforms: change where and how the blocks of an edit are placed. They work on what an operation
//! has computed, see [`Operation::relocated`](crate::op::Operation::relocated).

mod gather;
mod grammar;
pub mod named;

use std::fmt::Debug;
use std::ops::RangeInclusive;
use std::sync::Arc;

use crate::common::pos::{BlockBox, ChunkPos};
use crate::common::section::SectionContent;
use crate::common::shared::Failure;
use crate::op::Reach;
use crate::pattern::choices::Pick;
use crate::world::OldWorld;

pub use gather::Changes;
pub(crate) use gather::Column;
pub use grammar::{parse, suggest};

/// A rule for where changes go and what they become, asked chunk by chunk and by several workers at
/// once. Random choices depend only on seed and position.
pub trait Transform: Debug + Send + Sync {
    /// A box around the places where the changes of a box land.
    fn target(&self, of: &BlockBox) -> BlockBox;

    /// A box around the places from which changes land in a box.
    fn source(&self, of: &BlockBox) -> BlockBox;

    /// How far away along an axis the changes that land in a box come from at most.
    fn farthest(&self, to: &BlockBox) -> u32;

    /// How much longer something gets along each axis.
    fn stretch(&self) -> [f64; 3] {
        [1.0; 3]
    }

    /// What it reads of the old world around the places where something lands.
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    /// What went wrong while it was asked.
    fn failure(&self) -> Option<&Failure> {
        None
    }

    /// Does a part of what [`gather`](Self::gather) would do for a chunk and keeps it for that. Asked
    /// until the answer is `false`, where jobs have to be short. `heights` are those of the sections.
    fn prepare(&self, _at: ChunkPos, _from: &Changes, _heights: RangeInclusive<i32>) -> bool {
        false
    }

    /// Puts what lands in a chunk into its sections, which start as [`SectionContent::keep`].
    fn gather(&self, at: ChunkPos, from: &Changes, old: &dyn OldWorld, new: &mut [SectionContent]);
}

/// Transforms as they are put together in a text, for one edit.
#[derive(Clone, Debug)]
pub struct TransformPlan(pub(crate) Step);

/// A part of a [`TransformPlan`].
#[derive(Clone, Debug)]
pub(crate) enum Step {
    One(Arc<dyn Transform>),
    /// One after the other.
    All(Arc<[Step]>),
    /// Each change goes the way that the rule picks for the place it comes from. Where two land on one
    /// block, the later way wins.
    Choice(Arc<dyn Pick>, Arc<[Step]>),
}

impl TransformPlan {
    fn one(transform: impl Transform + 'static) -> Self {
        Self(Step::One(Arc::new(transform)))
    }

    /// First this one, then `next`.
    fn then(self, next: Self) -> Self {
        Self(Step::All([self.0, next.0].into()))
    }

    /// A box around the places where the changes of a box land.
    pub fn target(&self, of: &BlockBox) -> BlockBox {
        self.0.target(of)
    }

    /// How much longer something gets along each axis, at least 1.
    pub fn stretch(&self) -> [f64; 3] {
        self.0.stretch().map(|by| by.max(1.0))
    }
}

impl Step {
    pub fn target(&self, of: &BlockBox) -> BlockBox {
        match self {
            Self::One(transform) => transform.target(of),
            Self::All(steps) => steps.iter().fold(*of, |of, step| step.target(&of)),
            Self::Choice(_, steps) => {
                let all = steps.iter().map(|step| step.target(of));
                all.reduce(|a, b| a.union(&b)).unwrap_or(*of)
            }
        }
    }

    fn stretch(&self) -> [f64; 3] {
        let join = |a: [f64; 3], b: [f64; 3], both: fn(f64, f64) -> f64| {
            std::array::from_fn(|axis| both(a[axis], b[axis]))
        };
        match self {
            Self::One(transform) => transform.stretch(),
            Self::All(steps) => {
                let all = steps.iter().map(Self::stretch);
                all.fold([1.0; 3], |a, b| join(a, b, |a, b| a * b))
            }
            Self::Choice(_, steps) => {
                let all = steps.iter().map(Self::stretch);
                all.fold([0.0; 3], |a, b| join(a, b, f64::max))
            }
        }
    }

    /// How many transforms there are in it.
    fn count(&self) -> usize {
        match self {
            Self::One(_) => 1,
            Self::All(steps) | Self::Choice(_, steps) => steps.iter().map(Self::count).sum(),
        }
    }
}
