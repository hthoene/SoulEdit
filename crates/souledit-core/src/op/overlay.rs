//! Covering a surface: `//overlay`.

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
        let tops = highest(&*self.shape, at, old, |content, found| {
            found.subtract(&content.blocks.matching(&self.air));
        });
        for top in tops.into_iter().flatten() {
            let place = top.offset([0, 1, 0]);
            let is_air = old
                .state(place)
                .is_some_and(|state| self.air.contains(state));
            let section = usize::try_from((place.y >> 4) - first).ok();
            if is_air && let Some(set) = section.and_then(|section| places.get_mut(section)) {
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
