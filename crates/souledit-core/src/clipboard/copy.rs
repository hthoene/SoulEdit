//! Copying: `//copy` and `//cut`, and the first half of `//move` and `//stack`.

use std::fmt;
use std::sync::Arc;

use super::carry::{Carry, Found, Ways};
use super::{Clipboard, ContentBuilder, Copies, Missing, Room};
use crate::common::biome::BiomeId;
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::{BlockEntity, Section};
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateId;
use crate::mask::Mask;
use crate::op::{
    BlockOperation, CHUNKS_AT_ONCE, EntityOperation, Fill, Operation, Reach, SearchOperation,
    SearchStep, Walk,
};
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// As many sections as a step packs at most, so that it takes a few milliseconds.
const SECTIONS_AT_ONCE: usize = 512;

/// Fills a clipboard with the content of a shape. [`into_operation`](Self::into_operation) makes an
/// operation of it.
#[derive(Debug)]
pub struct Copy {
    /// What to fill. Its bounds are those of the shape.
    pub clipboard: Arc<Clipboard>,
    /// What to copy.
    pub shape: Arc<dyn Shape>,
    /// Blocks that do not match become air.
    pub mask: Option<Box<dyn Mask>>,
    /// The state of air.
    pub air: StateId,
    /// What to put in the place of the copied blocks, for a cut.
    pub cut: Option<Box<dyn Pattern>>,
    /// Where to put the copied blocks in the same edit.
    pub copies: Option<Copies>,
    /// Whether biomes are copied too. Those of the source stay.
    pub biomes: bool,
    /// Whether entities are copied too, and at most how many, those of all copies together. A cut
    /// removes them.
    pub entities: Option<u64>,
    /// Where the content goes.
    pub room: Room,
    /// The most block entities to copy.
    pub max_block_entities: u64,
    /// That of the context the mask and the pattern were read with.
    pub shared: Arc<Shared>,
}

/// A copy on its way.
struct Copying {
    copy: Copy,
    /// The chunks still to be read.
    chunks: Box<dyn Iterator<Item = ChunkPos> + Send + Sync>,
    chunks_at_once: usize,
    walk: Walk,
    builder: Option<ContentBuilder>,
    buffer: Section,
    biomes: Section<BiomeId>,
    /// The entities, if they are copied.
    found: Option<Found>,
}

impl Copy {
    /// The edit: what it does to blocks, and to entities if they are copied. If it does not get to
    /// its end, the clipboard stays without content.
    pub fn into_operation(self) -> (Operation, Option<Box<dyn EntityOperation>>) {
        let bounds = self.shape.bounds();
        let heights = bounds.section_heights().count().max(1);
        let found = self.entities.map(|_| Found::default());
        let is_cut = self.cut.is_some();
        let copies = self.copies.as_ref();
        let carry = found.clone().map(|found| Carry {
            shape: Arc::clone(&self.shape),
            clipboard: Arc::clone(&self.clipboard),
            found,
            is_cut,
            ways: copies.map_or_else(Ways::default, |copies| copies.ways(is_cut)),
            went: Vec::new(),
        });
        let search = Operation::Search(Box::new(Copying {
            chunks: Box::new(bounds.chunks()),
            chunks_at_once: (SECTIONS_AT_ONCE / heights).clamp(1, CHUNKS_AT_ONCE),
            walk: Walk::default(),
            builder: None,
            buffer: Section::uniform(StateId::KEEP),
            biomes: Section::uniform(BiomeId::KEEP),
            found,
            copy: self,
        }));
        (search, carry.map(|carry| Box::new(carry) as _))
    }
}

impl Copying {
    fn copy_section(&mut self, at: SectionPos, old: &dyn OldWorld) -> Result<(), Missing> {
        let (Some(builder), Some(content)) = (&mut self.builder, old.section(at)) else {
            return Ok(());
        };
        let set = self.copy.shape.blocks_in(at);
        if set.is_empty() {
            return Ok(());
        }
        let mut matching = set.clone();
        if let Some(mask) = &self.copy.mask {
            mask.retain(at, old, &mut matching);
        }
        let buffer = &mut self.buffer;
        if matching.is_full() {
            buffer.copy_from(&content.blocks);
        } else {
            buffer.fill(StateId::KEEP);
            buffer.fill_set(&set, self.copy.air);
            buffer.fill_from(&matching, &content.blocks, |block| block, Some);
        }
        let entities = content.block_entities.iter();
        let entities = entities.filter(|entity| matching.contains(entity.block));
        let entities: Vec<BlockEntity> = entities.cloned().collect();
        let biomes = content.biomes.as_ref().filter(|_| self.copy.biomes);
        let biomes = biomes.map(|biomes| {
            if set.is_full() {
                self.biomes.copy_from(biomes);
            } else {
                self.biomes.fill(BiomeId::KEEP);
                self.biomes.fill_from(&set, biomes, |block| block, Some);
            }
            &mut self.biomes
        });
        builder.put(at, buffer, entities, biomes)?;
        if builder.block_entities() > self.copy.max_block_entities {
            return Err(Missing::TooManyBlockEntities);
        }
        Ok(())
    }

    fn go_on(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> Result<SearchStep, Missing> {
        if self.builder.is_none() {
            let copy = &self.copy;
            let copies = copy.copies.as_ref().map_or(1, Copies::count);
            let found = self.found.as_ref().and_then(|found| found.get());
            let count = found.map_or(0, Vec::len) as u64;
            let most = copy.entities.unwrap_or(0);
            if count.saturating_mul(copies.into()) > most {
                return Err(Missing::TooManyEntities);
            }
            let builder = ContentBuilder::new(&copy.clipboard.bounds(), copy.room.clone())?;
            self.builder = Some(builder);
        }
        let heights = self.copy.shape.bounds().section_heights();
        if let Some(at) = self.walk.next(chunks, &heights) {
            self.copy_section(at, old)?;
            return Ok(SearchStep::Again);
        }
        // What was copied after a formula has failed does not count.
        if self.failure().is_some() {
            return Err(Missing::Cancelled);
        }
        let next: Vec<_> = self.chunks.by_ref().take(self.chunks_at_once).collect();
        if !next.is_empty() {
            return Ok(SearchStep::Read(next));
        }
        if let Some(builder) = self.builder.take() {
            let found = self.found.as_ref().and_then(|found| found.get());
            let entities = found.cloned().unwrap_or_default();
            self.copy.clipboard.fill(Ok(builder.finish(entities)?));
        }
        let mask = self.copy.mask.take();
        let left = self.copy.cut.take().map(|pattern| Fill {
            shape: Arc::clone(&self.copy.shape),
            mask,
            pattern,
            shared: Arc::clone(&self.copy.shared),
        });
        Ok(match (self.copy.copies.take(), left) {
            (Some(copies), left) => {
                SearchStep::Go(Operation::Block(Box::new(copies.leaving(left))))
            }
            (None, Some(fill)) => SearchStep::Go(Operation::Block(Box::new(fill))),
            (None, None) => SearchStep::Done,
        })
    }
}

impl SearchOperation for Copying {
    fn bounds(&self) -> BlockBox {
        let source = self.copy.shape.bounds();
        let copies = self.copy.copies.as_ref();
        copies.map_or(source, |copies| copies.bounds().union(&source))
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let copies = self.copy.copies.as_ref()?;
        copies.chunks_with(Some(self.copy.shape.bounds()))
    }

    fn reach(&self) -> Reach {
        let mask = self.copy.mask.as_ref();
        let mask = mask.map_or(Reach::NONE, |mask| mask.reach());
        Reach {
            biomes: mask.biomes || self.copy.biomes,
            ..mask
        }
    }

    fn failure(&self) -> Option<&Failure> {
        self.copy.shared.failure()
    }

    fn step(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        self.go_on(chunks, old).unwrap_or_else(|missing| {
            self.copy.clipboard.fill(Err(missing));
            SearchStep::Done
        })
    }
}

impl fmt::Debug for Copying {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Copying").field(&self.copy).finish()
    }
}
