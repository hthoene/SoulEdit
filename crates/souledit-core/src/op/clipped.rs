//! An operation that stays within a box.

use super::{BlockOperation, Reach, is_sparse};
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shared::Failure;
use crate::world::OldWorld;

/// The part of an operation that lies in a box: no section outside is computed, and no chunk there is
/// loaded or generated. Within the sections at its edge the operation itself is not cut; there
/// [`Allowed`](crate::engine::Allowed) has to say which blocks may change.
#[derive(Debug)]
pub struct Clipped {
    operation: Box<dyn BlockOperation>,
    bounds: BlockBox,
}

impl Clipped {
    /// `None` if nothing of the operation lies in the box.
    pub fn new(operation: Box<dyn BlockOperation>, within: &BlockBox) -> Option<Self> {
        let bounds = operation.bounds().intersection(within)?;
        Some(Self { operation, bounds })
    }
}

impl BlockOperation for Clipped {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let [min, max] = [self.bounds.min(), self.bounds.max()].map(|at| at.section().chunk());
        let mut chunks = self.operation.chunks()?;
        chunks.retain(|at| (min.x..=max.x).contains(&at.x) && (min.z..=max.z).contains(&at.z));
        is_sparse(&self.bounds, chunks.len()).then_some(chunks)
    }

    fn reach(&self) -> Reach {
        self.operation.reach()
    }

    fn failure(&self) -> Option<&Failure> {
        self.operation.failure()
    }

    fn can_repeat(&self) -> bool {
        self.operation.can_repeat()
    }

    fn has_parts(&self) -> bool {
        self.operation.has_parts()
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        self.operation.compute(at, old, new);
    }

    fn compute_part(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        part: &BlockSet,
        new: &mut SectionContent,
    ) {
        self.operation.compute_part(at, old, part, new);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::common::pos::BlockPos;
    use crate::common::state::StateId;
    use crate::op::{Fill, Sequence};
    use crate::pattern::Single;

    #[test]
    fn nothing_outside_the_box_is_looked_at() {
        let area =
            |from: i32, to: i32| BlockBox::new(BlockPos::new(from, 0, 0), BlockPos::new(to, 0, 0));
        let steps = || {
            let fill = |from, to| -> Box<dyn BlockOperation> {
                Box::new(Fill {
                    shape: Arc::new(area(from, to)),
                    mask: None,
                    pattern: Box::new(Single(StateId::KEEP)),
                    shared: Arc::default(),
                })
            };
            Box::new(Sequence::new(vec![fill(0, 40), fill(5_000, 5_001)]).unwrap())
        };
        let clipped = Clipped::new(steps(), &area(20, 100_000)).unwrap();
        assert_eq!(clipped.bounds(), area(20, 5_001));
        let chunks = clipped.chunks().unwrap();
        let chunks: Vec<_> = chunks.iter().map(|at| at.x).collect();
        assert_eq!(chunks, [1, 2, 312]);
        assert!(Clipped::new(steps(), &area(-9, -1)).is_none());
    }
}
