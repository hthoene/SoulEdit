//! Layers of natural ground: `//naturalize`.

use std::sync::Arc;

use super::surface::highest;
use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, ChunkPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::state::{StateId, StateSet};
use crate::world::OldWorld;

/// Turns the ground of a shape into grass, soil and stone, by the depth below the highest block
/// of ground in each column.
#[derive(Debug)]
pub struct Naturalize {
    /// Where.
    pub shape: Arc<dyn Shape>,
    /// What counts as ground; all else stays.
    pub ground: StateSet,
    /// No grass grows below these.
    pub covering: StateSet,
    /// The highest block.
    pub grass: StateId,
    /// The blocks below it, and the highest one if it is covered.
    pub soil: StateId,
    /// How many layers of them there are.
    pub soil_depth: i32,
    /// All deeper ones.
    pub stone: StateId,
}

impl ColumnOperation for Naturalize {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn reach(&self) -> Reach {
        // What covers the highest block may lie above the shape.
        Reach::blocks(1)
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let tops = highest(&*self.shape, at, old, |content, found| {
            content.blocks.retain_matching(found, &self.ground);
        });
        let Some(lowest) = tops.iter().flatten().map(|top| top.y).min() else {
            return;
        };
        for section in new {
            let at = at.section(section.y);
            let Some(content) = old.section(at) else {
                continue;
            };
            let mut ground = self.shape.blocks_in(at);
            content.blocks.retain_matching(&mut ground, &self.ground);
            if at.bounds().max().y < lowest - self.soil_depth {
                section.blocks.fill_set(&ground, self.stone);
                continue;
            }
            let (mut soil, mut stone) = (BlockSet::EMPTY, BlockSet::EMPTY);
            for block in ground.iter() {
                let Some(top) = tops[block.get() & 255] else {
                    continue;
                };
                match top.y - at.block(block).y {
                    0 => {
                        let above = old.state(top.offset([0, 1, 0]));
                        if above.is_some_and(|state| self.covering.contains(state)) {
                            soil.insert(block);
                        } else {
                            section.blocks.set(block, self.grass);
                        }
                    }
                    depth if depth <= self.soil_depth => soil.insert(block),
                    _ => stone.insert(block),
                }
            }
            section.blocks.fill_set(&soil, self.soil);
            section.blocks.fill_set(&stone, self.stone);
        }
    }
}
