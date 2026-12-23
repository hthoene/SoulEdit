//! Copies of the world as it was before the edit.

use std::sync::Arc;

use super::memory::Permit;
use super::plan::ChunkArea;
use crate::common::pos::{ChunkPos, SectionPos};
use crate::common::section::SectionContent;
use crate::world::OldWorld;

/// The old sections of a chunk.
#[derive(Debug)]
pub(super) struct OldColumn {
    /// From the lowest height read upwards, without gaps.
    pub sections: Vec<SectionContent>,
    /// Gives the memory back with the sections.
    pub _permit: Permit,
}

/// Old chunks of a rectangle, `None` where one was not loaded.
#[derive(Debug)]
pub(super) struct Grid {
    pub area: ChunkArea,
    /// By the numbers of `area`.
    pub columns: Vec<Option<Arc<OldColumn>>>,
}

/// What computing one chunk reads.
#[derive(Debug)]
pub(super) struct View {
    pub near: Grid,
    /// What the edit reads as a whole. Chunks in here are missing in `near`.
    pub area: Option<Arc<Grid>>,
}

impl OldColumn {
    pub fn section(&self, y: i32) -> Option<&SectionContent> {
        let from = self.sections.first()?.y;
        self.sections
            .get(usize::try_from(y.checked_sub(from)?).ok()?)
    }
}

impl Grid {
    pub fn column(&self, at: ChunkPos) -> Option<&Arc<OldColumn>> {
        if !self.area.contains(at) {
            return None;
        }
        let number = usize::try_from(self.area.number(at)).ok()?;
        self.columns.get(number)?.as_ref()
    }
}

impl View {
    pub fn column(&self, at: ChunkPos) -> Option<&Arc<OldColumn>> {
        let area = self.area.as_ref().and_then(|area| area.column(at));
        area.or_else(|| self.near.column(at))
    }
}

impl OldWorld for View {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        self.column(at.chunk())?.section(at.y)
    }
}
