//! The first part of an edit that has to look for what it changes.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::compute::{Content, Job, guarded};
use super::memory::Permit;
use super::plan::ChunkArea;
use super::view::OldColumn;
use super::{Failure, Piece};
use crate::common::light::SectionLight;
use crate::common::pos::{ChunkPos, SectionPos};
use crate::common::section::SectionContent;
use crate::op::{SearchOperation, SearchStep};
use crate::world::OldWorld;

/// Old chunks of any place, `None` for those that are not loaded.
pub(super) type Columns = HashMap<ChunkPos, Option<Arc<OldColumn>>>;

/// A search between its steps.
#[derive(Debug)]
pub(super) struct Searching {
    /// Away while a job works with it.
    pub operation: Option<Box<dyn SearchOperation>>,
    pub holds_others: bool,
    pub waits_for_all: bool,
    /// How many chunks around each one it reads.
    near: i32,
    area: Option<ChunkArea>,
    /// What it has asked for.
    pub asked: Vec<ChunkPos>,
    /// What is still to be read for that, the next one last.
    pub to_read: Vec<ChunkPos>,
    pub columns: Columns,
    /// How many chunks it has looked at.
    pub seen: u64,
    /// For what the operation holds.
    pub permit: Option<Permit>,
}

/// A step of a search as a job.
#[derive(Debug)]
pub(super) struct Search {
    pub operation: Box<dyn SearchOperation>,
    pub asked: Vec<ChunkPos>,
    pub columns: Columns,
    /// Whether it goes on without other chunks.
    pub is_through: bool,
    pub cancelled: Arc<AtomicBool>,
    /// What comes next, once it is known.
    pub next: Option<Result<SearchStep, Failure>>,
}

impl Searching {
    pub fn new(operation: Box<dyn SearchOperation>) -> Self {
        let reach = operation.reach();
        Self {
            holds_others: operation.holds_others(),
            waits_for_all: operation.waits_for_all(),
            near: i32::try_from(reach.blocks.div_ceil(16)).unwrap_or(i32::MAX),
            area: reach.area.as_ref().map(ChunkArea::of),
            operation: Some(operation),
            asked: Vec::new(),
            to_read: Vec::new(),
            columns: Columns::new(),
            seen: 0,
            permit: None,
        }
    }

    /// Takes the chunks the search wants next.
    pub fn ask(&mut self, chunks: Vec<ChunkPos>) {
        let around = chunks
            .iter()
            .map(|&chunk| ChunkArea::around(chunk, self.near));
        let all = around.chain(self.area).flat_map(ChunkArea::iter);
        self.to_read = if self.near == 0 && self.area.is_none() {
            all.collect()
        } else {
            let mut seen = std::collections::HashSet::new();
            all.filter(|&chunk| seen.insert(chunk)).collect()
        };
        self.to_read.reverse();
        self.asked = chunks;
    }

    /// The job for the next step, once everything is read.
    pub fn job(&mut self, cancelled: &Arc<AtomicBool>) -> Option<Search> {
        Some(Search {
            operation: self.operation.take()?,
            asked: std::mem::take(&mut self.asked),
            columns: std::mem::take(&mut self.columns),
            is_through: false,
            cancelled: Arc::clone(cancelled),
            next: None,
        })
    }
}

impl Job for Search {
    fn go_on(&mut self, piece: Piece, _: u64) -> bool {
        if self.cancelled.load(Relaxed) {
            self.next = Some(Ok(SearchStep::Done));
            return false;
        }
        let Self {
            operation,
            asked,
            columns,
            ..
        } = self;
        let chunks: &[_] = if self.is_through { &[] } else { asked };
        let step = match guarded(|| operation.step(chunks, columns)) {
            Ok(SearchStep::Again) => return true,
            Ok(step) => match operation.failure() {
                Some(failure) => Err(failure.into()),
                None => Ok(step),
            },
            Err(failure) => Err(failure),
        };
        // The way over the world's thread would take a tick where no job runs beside it.
        if piece == Piece::Section
            && let Ok(SearchStep::Read(chunks)) = &step
            && chunks.is_empty()
        {
            self.is_through = true;
            return true;
        }
        self.next = Some(step);
        false
    }

    fn done(self) -> Content {
        Content::Searched(Box::new(self))
    }
}

impl OldWorld for Columns {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        self.get(&at.chunk())?.as_ref()?.section(at.y)
    }

    fn light(&self, at: SectionPos) -> Option<&SectionLight> {
        self.get(&at.chunk())?.as_ref()?.light(at.y)
    }
}
