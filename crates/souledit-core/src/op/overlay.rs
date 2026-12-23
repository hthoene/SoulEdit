//! Covering a surface: `//overlay` and `//lay`.

use std::sync::Arc;

use super::surface::highest;
use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, ChunkPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateSet;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// Where the pattern of an [`Overlay`] goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    /// Above the highest block, if there is air.
    OnTop,
    /// In its place.
    Instead,
}

/// Puts a pattern on the highest block of a shape in each column, or in its place.
#[derive(Debug)]
pub struct Overlay {
    /// Where to look for the highest block. The pattern may come to lie right above it.
    pub shape: Arc<dyn Shape>,
    /// What does not count as a block and gives way.
    pub air: StateSet,
    /// Where to put the pattern.
    pub cover: Cover,
    /// What to put there.
    pub pattern: Box<dyn Pattern>,
    /// That of the context the pattern was read with.
    pub shared: Arc<Shared>,
}

impl ColumnOperation for Overlay {
    fn bounds(&self) -> BlockBox {
        let area = self.shape.bounds();
        let above = i32::from(self.cover == Cover::OnTop);
        BlockBox::new(area.min(), area.max().offset([0, above, 0]))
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
        let tops = highest(&*self.shape, at, old, |content, found| {
            found.subtract(&content.blocks.matching(&self.air));
        });
        for top in tops.into_iter().flatten() {
            let place = match self.cover {
                Cover::OnTop => top.offset([0, 1, 0]),
                Cover::Instead => top,
            };
            let is_free = self.cover == Cover::Instead
                || old
                    .state(place)
                    .is_some_and(|state| self.air.contains(state));
            let section = usize::try_from((place.y >> 4) - first).ok();
            if is_free && let Some(set) = section.and_then(|section| places.get_mut(section)) {
                set.insert(place.index());
            }
        }
        for (section, set) in new.iter_mut().zip(&places) {
            if !set.is_empty() {
                self.pattern.fill(at.section(section.y), old, set, section);
            }
        }
    }
}
