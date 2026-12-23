//! Blocks found by a search, kept one by one.

use std::collections::HashMap;
use std::sync::Arc;

use super::outline::Line;
use super::selection::{Click, Select, SelectionError};
use super::{Region, Shape, Sides};
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::BlockSet;

/// Any set of blocks, at least one. Takes one bit per block of the sections it touches; sections
/// with all their blocks are only a mark.
#[derive(Clone, PartialEq)]
pub struct FoundBlocks {
    /// `None` stands for all blocks of the section.
    sections: HashMap<SectionPos, Option<Box<BlockSet>>>,
    bounds: BlockBox,
    volume: u64,
}

impl FoundBlocks {
    /// The blocks of these sections; `None` if there are none. A section may come several times.
    pub fn new(sections: impl IntoIterator<Item = (SectionPos, BlockSet)>) -> Option<Self> {
        let mut found: Option<Self> = None;
        for (section, blocks) in sections {
            if let Some(found) = &mut found {
                found.add(section, &blocks);
            } else if let Some(bounds) = extent(section, &blocks) {
                let mut start = Self {
                    sections: HashMap::new(),
                    bounds,
                    volume: 0,
                };
                start.add(section, &blocks);
                found = Some(start);
            }
        }
        found
    }

    /// Adds blocks of one section.
    pub fn add(&mut self, section: SectionPos, blocks: &BlockSet) {
        let Some(extent) = extent(section, blocks) else {
            return;
        };
        self.bounds = self.bounds.union(&extent);
        let mut before = 0;
        let kept = self
            .sections
            .entry(section)
            .and_modify(|kept| before = kept.as_ref().map_or(4096, |set| set.count()))
            .or_insert_with(|| Some(Box::new(BlockSet::EMPTY)));
        if let Some(set) = kept {
            set.unite(blocks);
            self.volume += u64::from(set.count() - before);
            if set.is_full() {
                *kept = None;
            }
        }
    }

    /// Whether nothing is left after [`take`](Self::take).
    pub fn is_empty(&self) -> bool {
        self.volume == 0
    }

    /// Takes blocks of one section out. Leaves in `blocks` those that were there. The box around
    /// all stays as it was.
    pub fn take(&mut self, section: SectionPos, blocks: &mut BlockSet) {
        let Some(kept) = self.sections.get_mut(&section) else {
            *blocks = BlockSet::EMPTY;
            return;
        };
        if let Some(set) = kept {
            blocks.intersect(set);
        }
        if blocks.is_empty() {
            return;
        }
        kept.get_or_insert_with(|| Box::new(BlockSet::FULL))
            .subtract(blocks);
        self.volume -= u64::from(blocks.count());
    }

    /// Adds all blocks of another set.
    pub fn unite(&mut self, other: &Self) {
        for (&section, blocks) in &other.sections {
            self.add(section, blocks.as_deref().unwrap_or(&BlockSet::FULL));
        }
    }
}

impl std::fmt::Debug for FoundBlocks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FoundBlocks({} in {:?})", self.volume, self.bounds)
    }
}

/// The smallest box around the blocks of a section.
#[allow(
    clippy::cast_possible_wrap,
    reason = "numbers of bits and rows in a section"
)]
fn extent(section: SectionPos, blocks: &BlockSet) -> Option<BlockBox> {
    let (mut columns, mut rows, mut layers) = (0_u64, 0_u16, 0_u16);
    for (y, layer) in blocks.words().as_chunks::<4>().0.iter().enumerate() {
        for (z, word) in layer.iter().enumerate() {
            columns |= word;
            for row in 0..4 {
                rows |= u16::from(word >> (row * 16) & 0xffff != 0) << (z * 4 + row);
            }
        }
        layers |= u16::from(layer.iter().any(|&word| word != 0)) << y;
    }
    let columns = columns | columns >> 32;
    let columns = columns | columns >> 16;
    #[allow(clippy::cast_possible_truncation, reason = "all rows are joined there")]
    let columns = columns as u16;
    if columns == 0 {
        return None;
    }
    let first = section.bounds().min();
    let low = [columns, layers, rows].map(|bits| bits.trailing_zeros() as i32);
    let high = [columns, layers, rows].map(|bits| 15 - bits.leading_zeros() as i32);
    Some(BlockBox::new(first.offset(low), first.offset(high)))
}

impl Shape for FoundBlocks {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        match self.sections.get(&section) {
            None => BlockSet::EMPTY,
            Some(None) => BlockSet::FULL,
            Some(Some(blocks)) => BlockSet::clone(blocks),
        }
    }
}

impl Region for FoundBlocks {
    fn volume(&self) -> u64 {
        self.volume
    }

    /// The box around the blocks: their own surface has no bound.
    fn outline(&self) -> Vec<Line> {
        self.bounds.outline()
    }
}

/// The blocks found so far. A click does not change it: the caller searches and hands the result
/// to [`replace`](Self::replace) or [`add`](Self::add).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FuzzySelection(pub Option<Arc<FoundBlocks>>);

impl FuzzySelection {
    /// Takes the result of a search after a first click.
    pub fn replace(&mut self, found: FoundBlocks) {
        self.0 = Some(Arc::new(found));
    }

    /// Adds the result of a search after a second click. Running edits keep the old blocks.
    pub fn add(&mut self, found: FoundBlocks) {
        match &mut self.0 {
            Some(blocks) => Arc::make_mut(blocks).unite(&found),
            None => self.replace(found),
        }
    }
}

impl Select for FuzzySelection {
    fn first(&mut self, _pos: BlockPos) -> Click {
        Click::Search
    }

    fn second(&mut self, _pos: BlockPos, _max_points: usize) -> Result<Click, SelectionError> {
        Ok(Click::Search)
    }

    fn points(&self) -> Vec<BlockPos> {
        Vec::new()
    }

    fn region(&self) -> Result<Arc<dyn Region>, SelectionError> {
        let blocks = self.0.clone().ok_or(SelectionError::MissingBlocks)?;
        Ok(blocks)
    }

    fn resize(&mut self, _sides: &Sides) -> Result<(), SelectionError> {
        Err(SelectionError::FixedSize)
    }

    fn shift(&mut self, _by: [i32; 3]) -> Result<(), SelectionError> {
        Err(SelectionError::FixedPlace)
    }
}
