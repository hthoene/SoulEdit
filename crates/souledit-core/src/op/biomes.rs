//! Counting the blocks of a shape by their biome.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, OnceLock};

use super::{CHUNKS_AT_ONCE, Operation, Reach, SearchOperation, SearchStep, Walk, is_sparse};
use crate::common::biome::BiomeId;
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::shape::Shape;
use crate::world::OldWorld;

/// As many sections as a step looks at, so that it takes a few milliseconds.
const SECTIONS_AT_ONCE: usize = 512;

/// Biomes with the number of their blocks, the most frequent one first. Empty until the count is
/// through.
pub type BiomeShares = OnceLock<Vec<(BiomeId, u64)>>;

/// Counts the blocks of a shape in each biome and changes nothing.
pub struct BiomeCount {
    shape: Arc<dyn Shape>,
    chunks: Box<dyn Iterator<Item = ChunkPos> + Send + Sync>,
    walk: Walk,
    counts: BTreeMap<u16, (BiomeId, u64)>,
    shares: Arc<BiomeShares>,
}

impl BiomeCount {
    /// The operation. Its result goes into `shares`.
    pub fn operation(shape: Arc<dyn Shape>, shares: Arc<BiomeShares>) -> Operation {
        let chunks: Box<dyn Iterator<Item = _> + Send + Sync> = match shape.chunks() {
            Some(chunks) => Box::new(chunks.into_iter()),
            None => Box::new(shape.bounds().chunks()),
        };
        Operation::Search(Box::new(Self {
            shape,
            chunks,
            walk: Walk::default(),
            counts: BTreeMap::new(),
            shares,
        }))
    }

    fn count(&mut self, at: SectionPos, old: &dyn OldWorld) {
        let Some(biomes) = old.section(at).and_then(|section| section.biomes.as_ref()) else {
            return;
        };
        let mut left = self.shape.blocks_in(at);
        for &biome in biomes.palette() {
            let mut here = biomes.blocks_of(biome);
            here.intersect(&left);
            if !here.is_empty() {
                // A palette may name a biome twice.
                left.subtract(&here);
                let (_, count) = self.counts.entry(biome.get()).or_insert((biome, 0));
                *count += u64::from(here.count());
            }
        }
    }
}

impl fmt::Debug for BiomeCount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BiomeCount")
            .field("shape", &self.shape)
            .finish_non_exhaustive()
    }
}

impl SearchOperation for BiomeCount {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let chunks = self.shape.chunks()?;
        is_sparse(&self.shape.bounds(), chunks.len()).then_some(chunks)
    }

    fn reach(&self) -> Reach {
        Reach {
            biomes: true,
            ..Reach::NONE
        }
    }

    fn holds_others(&self) -> bool {
        false
    }

    fn step(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        let heights = self.shape.bounds().section_heights();
        if let Some(at) = self.walk.next(chunks, &heights) {
            self.count(at, old);
            return SearchStep::Again;
        }
        let at_once = (SECTIONS_AT_ONCE / heights.count().max(1)).clamp(1, CHUNKS_AT_ONCE);
        let next: Vec<_> = self.chunks.by_ref().take(at_once).collect();
        if !next.is_empty() {
            return SearchStep::Read(next);
        }
        let mut shares: Vec<_> = std::mem::take(&mut self.counts).into_values().collect();
        shares.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
        // Nobody else fills it.
        let _ = self.shares.set(shares);
        SearchStep::Done
    }
}
