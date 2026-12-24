//! Copies of the world as it was before the edit.

use std::sync::Arc;

use super::Failure;
use super::memory::Permit;
use super::plan::ChunkArea;
use super::waiting::{Packed, Unpacked};
use crate::common::light::SectionLight;
use crate::common::pos::{BlockPos, ChunkPos, SectionPos};
use crate::common::section::SectionContent;
use crate::common::state::StateId;
use crate::world::{Later, OldWorld};

/// The old sections of a chunk.
#[derive(Debug)]
pub(super) struct OldColumn {
    /// From the lowest height read upwards, without gaps; empty if they are packed.
    pub sections: Vec<SectionContent>,
    pub packed: Option<Packed>,
    /// The light of all sections read, if the edit asks for it. It is never packed.
    pub light: Option<Arc<OldLight>>,
    /// Gives the memory back with the sections.
    pub _permit: Permit,
}

/// The light of a chunk from one height on.
#[derive(Debug)]
pub(super) struct OldLight {
    pub from: i32,
    pub sections: Vec<SectionLight>,
    /// Gives the memory back with the light.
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
    pub unpacked: ViewCache,
    /// Only if another plugin is asked and the work can be done again.
    pub later: Option<Box<Later>>,
}

/// What was unpacked of both grids.
#[derive(Debug, Default)]
pub(super) struct ViewCache {
    near: Unpacked,
    area: Unpacked,
}

/// Unpacked sections that a job keeps between two sections it computes: 4 MiB.
const MOST_UNPACKED: usize = 512;

impl OldColumn {
    pub fn section(&self, y: i32) -> Option<&SectionContent> {
        let from = self.sections.first()?.y;
        self.sections
            .get(usize::try_from(y.checked_sub(from)?).ok()?)
    }

    pub fn light(&self, y: i32) -> Option<&SectionLight> {
        let light = self.light.as_ref()?;
        let place = usize::try_from(y.checked_sub(light.from)?).ok()?;
        light.sections.get(place)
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

impl View {
    /// A section that is packed, `None` if there is none.
    #[cold]
    fn unpack(&self, at: SectionPos) -> Option<&SectionContent> {
        let chunk = at.chunk();
        let (cache, grid) = match &self.area {
            Some(area) if area.area.contains(chunk) => (&self.unpacked.area, &**area),
            _ => (&self.unpacked.near, &self.near),
        };
        let number = usize::try_from(grid.area.number(chunk)).ok()?;
        let column = grid.columns.get(number)?.as_ref()?;
        cache.section(grid.columns.len(), number, column, at.y)
    }

    /// Bounds what is unpacked, while nobody reads.
    pub fn trim(&mut self) {
        self.unpacked.near.trim(MOST_UNPACKED);
        self.unpacked.area.trim(MOST_UNPACKED);
    }

    /// Why packed sections could not be read. What was computed from them is wrong.
    pub fn failure(&self) -> Option<Failure> {
        let ViewCache { near, area } = &self.unpacked;
        near.failure().or_else(|| area.failure())
    }
}

impl OldWorld for View {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        let column = self.column(at.chunk())?;
        match column.section(at.y) {
            None if column.packed.is_some() => self.unpack(at),
            section => section,
        }
    }

    fn light(&self, at: SectionPos) -> Option<&SectionLight> {
        self.column(at.chunk())?.light(at.y)
    }

    fn later(&self) -> Option<&Later> {
        self.later.as_deref()
    }

    fn state(&self, at: BlockPos) -> Option<StateId> {
        let section = at.section();
        let column = self.column(section.chunk())?;
        if let Some(content) = column.section(section.y) {
            return Some(content.blocks.get(at.index()));
        }
        let packed = column.packed.as_ref()?;
        packed.state(section.y, at.index()).or_else(|| {
            let content = self.unpack(section)?;
            Some(content.blocks.get(at.index()))
        })
    }
}
