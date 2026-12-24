//! Any operation, limited to the blocks that match a mask.

use std::sync::Arc;

use super::{BlockOperation, ColumnOperation, Operation, Reach, SearchOperation, SearchStep};
use crate::common::biome::BiomeId;
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shared::Failure;
use crate::common::state::StateId;
use crate::mask::Mask;
use crate::world::{Later, OldWorld};

/// An operation of which only what matches a mask is kept.
#[derive(Debug)]
struct Masked<O: ?Sized> {
    mask: Arc<dyn Mask>,
    /// Whether the mask looks at the blocks that are placed.
    of_new: bool,
    operation: Box<O>,
}

impl Operation {
    /// The same operation, changing only blocks that match `mask`. The mask looks at the world
    /// before the edit.
    #[must_use]
    pub fn masked(self, mask: Arc<dyn Mask>) -> Self {
        self.limited(mask, false)
    }

    /// The same operation, placing only blocks that match `mask`. The mask sees the section with
    /// its new blocks, and everything around it as it was.
    #[must_use]
    pub fn placing(self, mask: Arc<dyn Mask>) -> Self {
        self.limited(mask, true)
    }

    fn limited(self, mask: Arc<dyn Mask>, of_new: bool) -> Self {
        match self {
            Self::Block(operation) => Self::Block(Box::new(Masked {
                mask,
                of_new,
                operation,
            })),
            Self::Column(operation) => Self::Column(Box::new(Masked {
                mask,
                of_new,
                operation,
            })),
            Self::Search(operation) => Self::Search(Box::new(Masked {
                mask,
                of_new,
                operation,
            })),
        }
    }
}

/// A section as it will be, and everything else as it was.
struct Changed<'a> {
    at: SectionPos,
    content: SectionContent,
    old: &'a dyn OldWorld,
}

impl OldWorld for Changed<'_> {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        if at == self.at {
            Some(&self.content)
        } else {
            self.old.section(at)
        }
    }

    fn later(&self) -> Option<&Later> {
        self.old.later()
    }
}

/// Leaves only the new content of blocks that match, among those of `part`.
fn limit(
    (mask, of_new): (&dyn Mask, bool),
    at: SectionPos,
    old: &dyn OldWorld,
    part: &BlockSet,
    new: &mut SectionContent,
) {
    let mut set = new.blocks.blocks_where(|state| state != StateId::KEEP);
    for entity in &new.block_entities {
        set.insert(entity.block);
    }
    if let Some(biomes) = &new.biomes {
        set.unite(&biomes.blocks_where(|biome| biome != BiomeId::KEEP));
    }
    set.intersect(part);
    if set.is_empty() {
        return;
    }
    let mut left_out = set.clone();
    let before = old.section(at).filter(|_| of_new);
    if let Some(mut content) = before.cloned() {
        content.lay_over(new);
        mask.retain(at, &Changed { at, content, old }, &mut set);
    } else {
        mask.retain(at, old, &mut set);
    }
    left_out.subtract(&set);
    if left_out == BlockSet::EMPTY {
        return;
    }
    new.blocks.fill_set(&left_out, StateId::KEEP);
    new.block_entities
        .retain(|entity| !left_out.contains(entity.block));
    if let Some(biomes) = &mut new.biomes {
        biomes.fill_set(&left_out, BiomeId::KEEP);
    }
}

impl BlockOperation for Masked<dyn BlockOperation> {
    fn bounds(&self) -> BlockBox {
        self.operation.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        self.operation.chunks()
    }

    fn reach(&self) -> Reach {
        self.operation.reach().and(self.mask.reach())
    }

    fn failure(&self) -> Option<&Failure> {
        self.operation.failure().or_else(|| self.mask.failure())
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        self.operation.compute(at, old, new);
        limit((&*self.mask, self.of_new), at, old, &BlockSet::FULL, new);
    }

    fn can_repeat(&self) -> bool {
        self.operation.can_repeat()
    }

    fn has_parts(&self) -> bool {
        self.operation.has_parts()
    }

    fn compute_part(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        part: &BlockSet,
        new: &mut SectionContent,
    ) {
        self.operation.compute_part(at, old, part, new);
        limit((&*self.mask, self.of_new), at, old, part, new);
    }
}

impl ColumnOperation for Masked<dyn ColumnOperation> {
    fn bounds(&self) -> BlockBox {
        self.operation.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        self.operation.chunks()
    }

    fn reach(&self) -> Reach {
        self.operation.reach().and(self.mask.reach())
    }

    fn failure(&self) -> Option<&Failure> {
        self.operation.failure().or_else(|| self.mask.failure())
    }

    fn can_repeat(&self) -> bool {
        self.operation.can_repeat()
    }

    fn prepare(&self, at: ChunkPos, old: &dyn OldWorld) -> bool {
        self.operation.prepare(at, old)
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        self.operation.compute(at, old, new);
        for section in new {
            limit(
                (&*self.mask, self.of_new),
                at.section(section.y),
                old,
                &BlockSet::FULL,
                section,
            );
        }
    }
}

/// The search sees everything; what it finds to do is limited.
impl SearchOperation for Masked<dyn SearchOperation> {
    fn bounds(&self) -> BlockBox {
        self.operation.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        self.operation.chunks()
    }

    fn reach(&self) -> Reach {
        self.operation.reach().and(self.mask.reach())
    }

    fn holds_others(&self) -> bool {
        self.operation.holds_others()
    }

    fn waits_for_all(&self) -> bool {
        self.operation.waits_for_all()
    }

    fn failure(&self) -> Option<&Failure> {
        self.operation.failure().or_else(|| self.mask.failure())
    }

    fn bytes(&self) -> usize {
        self.operation.bytes()
    }

    fn step(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        match self.operation.step(chunks, old) {
            SearchStep::Go(next) => {
                SearchStep::Go(next.limited(Arc::clone(&self.mask), self.of_new))
            }
            step => step,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::{BlockIndex, BlockPos};
    use crate::op::Fill;
    use crate::sim::landscape;

    #[test]
    fn a_masked_operation_changes_what_the_mask_in_the_command_would() {
        let (world, context) = landscape(3);
        let area = BlockBox::new(BlockPos::new(-5, 3, -5), BlockPos::new(12, 20, 12));
        for (mask, pattern) in [
            ("stone,<air", "chest"),
            ("!##wool", "$desert"),
            ("#air", "dirt"),
        ] {
            let mask = || crate::mask::parse(mask, &context).unwrap();
            let fill = |mask| Fill {
                shape: Arc::new(area),
                mask,
                pattern: crate::pattern::parse(pattern, &context).unwrap(),
                shared: Arc::clone(&context.shared),
            };
            let direct = fill(Some(mask()));
            let wrapped = Operation::Block(Box::new(fill(None))).masked(mask().into());
            assert_eq!(wrapped.reach(), direct.reach());
            let Operation::Block(wrapped) = wrapped else {
                unreachable!()
            };
            for (chunk, y) in area.chunks().flat_map(|c| (0..2).map(move |y| (c, y))) {
                let at = chunk.section(y);
                let [mut one, mut two] = [SectionContent::keep(y), SectionContent::keep(y)];
                direct.compute(at, &world, &mut one);
                wrapped.compute(at, &world, &mut two);
                assert!(one.blocks == two.blocks && one.block_entities == two.block_entities);
                let biome = |section: &SectionContent, block| {
                    let biomes = section.biomes.as_ref();
                    biomes.map_or(BiomeId::KEEP, |biomes| biomes.get(block))
                };
                assert!(BlockIndex::all().all(|block| biome(&one, block) == biome(&two, block)));
            }
        }
    }
}
