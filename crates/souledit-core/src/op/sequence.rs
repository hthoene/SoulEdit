//! Several operations as one edit: one history entry, one limit, one end.

use super::{BlockOperation, Reach, is_sparse};
use crate::common::light::SectionLight;
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::SectionContent;
use crate::common::shared::Failure;
use crate::world::{Later, OldWorld};

/// Carries out steps one after the other, each on what the ones before have left.
///
/// A section is computed on its own, so a step that looks beyond single blocks, such as a mask for
/// blocks above others, sees the world as it was before the first step.
#[derive(Debug)]
pub struct Sequence {
    /// Each with its bounds.
    steps: Vec<(BlockBox, Box<dyn BlockOperation>)>,
    bounds: BlockBox,
}

impl Sequence {
    /// These steps; `None` without any.
    pub fn new(steps: Vec<Box<dyn BlockOperation>>) -> Option<Self> {
        let steps: Vec<_> = steps
            .into_iter()
            .map(|step| (step.bounds(), step))
            .collect();
        let bounds = steps.iter().map(|(bounds, _)| *bounds);
        let bounds = bounds.reduce(|all, one| all.union(&one))?;
        Some(Self { steps, bounds })
    }
}

/// The world with the steps so far in the section that is computed.
struct Seen<'a> {
    old: &'a dyn OldWorld,
    at: SectionPos,
    now: &'a SectionContent,
}

impl OldWorld for Seen<'_> {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        if at == self.at {
            Some(self.now)
        } else {
            self.old.section(at)
        }
    }

    fn light(&self, at: SectionPos) -> Option<&SectionLight> {
        self.old.light(at)
    }

    fn later(&self) -> Option<&Later> {
        self.old.later()
    }
}

/// Whether something looks at nothing but the block itself.
const fn is_alone(reach: &Reach) -> bool {
    reach.blocks == 0 && !reach.columns && reach.area.is_none()
}

impl BlockOperation for Sequence {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        /// So many in all steps together are looked through.
        const MOST: usize = 1 << 20;
        let mut chunks = Vec::new();
        for (bounds, step) in &self.steps {
            match step.chunks() {
                Some(some) => chunks.extend(some),
                None => chunks.extend(bounds.chunks().take(MOST + 1)),
            }
            if chunks.len() > MOST {
                return None;
            }
        }
        chunks.sort_unstable_by_key(|chunk| (chunk.x, chunk.z));
        chunks.dedup();
        is_sparse(&self.bounds, chunks.len()).then_some(chunks)
    }

    fn reach(&self) -> Reach {
        let reaches = self.steps.iter().map(|(_, step)| step.reach());
        reaches.fold(Reach::NONE, Reach::and)
    }

    fn failure(&self) -> Option<&Failure> {
        self.steps.iter().find_map(|(_, step)| step.failure())
    }

    fn can_repeat(&self) -> bool {
        self.steps.iter().all(|(_, step)| step.can_repeat())
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        let own = at.bounds();
        let touches = |(bounds, _): &&(BlockBox, _)| bounds.intersection(&own).is_some();
        let mut steps = self.steps.iter().filter(touches).peekable();
        let Some((_, first)) = steps.next() else {
            return;
        };
        first.compute(at, old, new);
        if steps.peek().is_none() {
            return;
        }
        let Some(mut now) = old.section(at).cloned() else {
            return;
        };
        now.lay_over(new);
        let mut layer = SectionContent::keep(new.y);
        for (_, step) in steps {
            layer.reset(new.y);
            if is_alone(&step.reach()) {
                step.compute(at, &Seen { old, at, now: &now }, &mut layer);
            } else {
                step.compute(at, old, &mut layer);
            }
            now.lay_over(&layer);
            if layer.biomes.is_some() {
                new.biomes_mut();
            }
            new.lay_over(&layer);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::common::pos::BlockPos;
    use crate::common::section::BlockSet;
    use crate::common::section::Section;
    use crate::common::shared::Shared;
    use crate::common::state::StateId;
    use crate::mask::Mask;
    use crate::op::Fill;
    use crate::pattern::Single;

    const fn state(id: u32) -> StateId {
        match StateId::new(id) {
            Some(state) => state,
            None => StateId::KEEP,
        }
    }

    struct Uniform(SectionContent);

    impl OldWorld for Uniform {
        fn section(&self, _: SectionPos) -> Option<&SectionContent> {
            Some(&self.0)
        }
    }

    /// The blocks of a state, and as many blocks beside as are said to be looked at.
    #[derive(Debug)]
    struct Only(StateId, u32);

    impl Mask for Only {
        fn reach(&self) -> Reach {
            Reach::blocks(self.1)
        }

        fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
            set.intersect(&old.section(at).unwrap().blocks.blocks_of(self.0));
        }
    }

    fn fill(from: i32, to: i32, mask: Option<Only>, with: u32) -> Box<dyn BlockOperation> {
        let block = |x| BlockPos::new(x, 0, 0);
        Box::new(Fill {
            shape: Arc::new(BlockBox::new(block(from), block(to))),
            mask: mask.map(|mask| Box::new(mask) as _),
            pattern: Box::new(Single(state(with))),
            shared: Arc::<Shared>::default(),
        })
    }

    #[test]
    fn each_step_works_on_what_the_ones_before_have_left() {
        let old = Uniform(SectionContent {
            blocks: Section::uniform(state(1)),
            ..SectionContent::keep(0)
        });
        let steps = vec![
            fill(0, 9, None, 5),
            // Only where the first one was, not on the ones that were there before.
            fill(5, 12, Some(Only(state(5), 0)), 6),
            // Whoever looks around sees the world before.
            fill(0, 12, Some(Only(state(5), 1)), 7),
            fill(0, 1, None, 1),
            fill(1_000, 1_001, None, 8),
        ];
        let all = Sequence::new(steps).unwrap();
        assert_eq!(all.bounds().max().x, 1_001);
        assert_eq!(all.chunks().unwrap().len(), 2);
        let mut new = SectionContent::keep(0);
        all.compute(SectionPos::new(0, 0, 0), &old, &mut new);
        let row = (0..14).map(|x| new.blocks.get(BlockPos::new(x, 0, 0).index()));
        let row: Vec<_> = row.map(StateId::get).collect();
        let keep = StateId::KEEP.get();
        let expected = [1, 1, 5, 5, 5, 6, 6, 6, 6, 6, keep, keep, keep, keep];
        assert_eq!(row, expected);
        assert!(Sequence::new(Vec::new()).is_none());
    }
}
