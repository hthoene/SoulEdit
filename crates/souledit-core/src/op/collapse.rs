//! Blocks that fall down: `//fall`.

use std::sync::Arc;

use super::moving::{copy_block, empty_replaced};
use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, ChunkPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateSet;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// Lets the blocks of a shape fall in their columns until they lie on something. They keep their
/// order and their data.
#[derive(Debug)]
pub struct Collapse {
    /// What falls.
    pub shape: Arc<dyn Shape>,
    /// The lowest block of the world.
    pub floor: i32,
    /// Whether nothing leaves the shape.
    pub stays_inside: bool,
    /// What does not count as a block.
    pub air: StateSet,
    /// What takes the places that are left.
    pub pattern: Box<dyn Pattern>,
    /// That of the context the pattern was read with.
    pub shared: Arc<Shared>,
}

/// The blocks of a chunk from the lowest section on.
struct Column<'a> {
    first: i32,
    old: Vec<Option<&'a SectionContent>>,
    /// Those of the shape.
    inside: Vec<BlockSet>,
    /// All but air.
    firm: Vec<BlockSet>,
}

impl Column<'_> {
    /// The place of a height in the lists.
    fn section(&self, y: i32) -> usize {
        usize::try_from((y >> 4) - self.first).unwrap_or(usize::MAX)
    }

    fn holds(&self, sets: &[BlockSet], x: i32, y: i32, z: i32) -> bool {
        let set = sets.get(self.section(y));
        set.is_some_and(|set| set.contains(BlockIndex::at(x, y, z)))
    }
}

impl ColumnOperation for Collapse {
    fn bounds(&self) -> BlockBox {
        let area = self.shape.bounds();
        if self.stays_inside {
            return area;
        }
        let y = self.floor.min(area.min().y);
        BlockBox::new(BlockPos { y, ..area.min() }, area.max())
    }

    fn reach(&self) -> Reach {
        self.pattern.reach()
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let Some(first) = new.first().map(|section| section.y) else {
            return;
        };
        let sections = new.iter().map(|section| at.section(section.y));
        let old_sections: Vec<_> = sections.clone().map(|at| old.section(at)).collect();
        let firm = old_sections.iter().map(|content| {
            let mut firm = BlockSet::FULL;
            if let Some(content) = content {
                firm.subtract(&content.blocks.matching(&self.air));
            }
            firm
        });
        let column = Column {
            first,
            firm: firm.collect(),
            inside: sections.map(|at| self.shape.blocks_in(at)).collect(),
            old: old_sections,
        };
        let (low, high) = (self.shape.bounds().min().y, self.shape.bounds().max().y);
        let mut left = vec![BlockSet::EMPTY; new.len()];
        for (x, z) in (0..256).map(|place| (place & 15, place >> 4)) {
            let is_empty = |set: &BlockSet| {
                let rows = (0..16).map(|y| set.row(BlockIndex::at(0, y, z)));
                rows.fold(0, |all, row| all | row) >> x & 1 == 0
            };
            if column.inside.iter().all(is_empty) {
                continue;
            }
            // The highest block that carries others.
            let mut support = low - 1;
            if !self.stays_inside {
                while support >= self.floor && !column.holds(&column.firm, x, support, z) {
                    support -= 1;
                }
            }
            for y in low..=high {
                let is_firm = column.holds(&column.firm, x, y, z);
                if !column.holds(&column.inside, x, y, z) {
                    if is_firm || self.stays_inside {
                        support = y;
                    }
                    continue;
                }
                if !is_firm {
                    continue;
                }
                support += 1;
                if support == y {
                    continue;
                }
                let (from, to) = (column.section(y), column.section(support));
                if let (Some(content), Some(new)) = (column.old[from], new.get_mut(to)) {
                    let block = (content, BlockIndex::at(x, y, z));
                    let landed = BlockIndex::at(x, support, z);
                    copy_block(block, landed, new);
                    left[to].remove(landed);
                    left[from].insert(block.1);
                }
            }
        }
        for ((section, set), content) in new.iter_mut().zip(&left).zip(&column.old) {
            if !set.is_empty() {
                self.pattern.fill(at.section(section.y), old, set, section);
            }
            if let Some(content) = content {
                empty_replaced(content, section);
            }
        }
    }
}
