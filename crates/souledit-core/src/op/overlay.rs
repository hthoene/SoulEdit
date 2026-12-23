//! Covering a surface: `//overlay`.

use std::sync::Arc;

use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, ChunkPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateSet;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// Puts a pattern on top of the highest block of a shape in each column, if there is air.
#[derive(Debug)]
pub struct Overlay {
    /// Where to look for the highest block. The pattern may come to lie right above it.
    pub shape: Arc<dyn Shape>,
    /// What does not count as a block and gives way.
    pub air: StateSet,
    /// What to put there.
    pub pattern: Box<dyn Pattern>,
    /// That of the context the pattern was read with.
    pub shared: Arc<Shared>,
}

impl ColumnOperation for Overlay {
    fn bounds(&self) -> BlockBox {
        let area = self.shape.bounds();
        BlockBox::new(area.min(), area.max().offset([0, 1, 0]))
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
        let mut places = vec![BlockSet::EMPTY; new.len()];
        // The columns of which nothing is found yet, as rows along x.
        let mut open = [u16::MAX; 16];
        for section in new.iter().rev() {
            let at = at.section(section.y);
            let Some(content) = old.section(at) else {
                continue;
            };
            let mut found = self.shape.blocks_in(at);
            for (row, z) in rows() {
                found.set_row(row, found.row(row) & open[z]);
            }
            found.subtract(&content.blocks.matching(&self.air));
            let mut tops = [None; 256];
            // From the bottom up, so the highest one of a column stays.
            for block in found.iter() {
                tops[block.get() & 255] = Some(at.block(block));
            }
            for (row, z) in rows() {
                open[z] &= !found.row(row);
            }
            for top in tops.into_iter().flatten() {
                let place: BlockPos = top.offset([0, 1, 0]);
                let is_air = old
                    .state(place)
                    .is_some_and(|state| self.air.contains(state));
                let section = usize::try_from((place.y >> 4) - first).ok();
                if is_air && let Some(set) = section.and_then(|section| places.get_mut(section)) {
                    set.insert(place.index());
                }
            }
        }
        for (section, set) in new.iter_mut().zip(&places) {
            if !set.is_empty() {
                self.pattern.fill(at.section(section.y), old, set, section);
            }
        }
    }
}

/// The first block of each row along x, with its z.
fn rows() -> impl Iterator<Item = (BlockIndex, usize)> {
    BlockIndex::all().step_by(16).zip((0..16).cycle())
}
