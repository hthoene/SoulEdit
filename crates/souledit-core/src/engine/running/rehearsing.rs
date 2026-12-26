//! An edit that is only rehearsed: it reads, computes, counts and pays as always, but no recorder
//! hears of it, and its chunks are noted in place of being written.

use super::super::compute::Column;
use super::super::memory::Memory;
use super::super::{Edit, EditId, End, Executor, Rehearsal};
use super::{Running, Tools};
use crate::world::WorldAccess;

impl Running {
    /// Begins to rehearse an edit, without what it does to entities.
    pub fn rehearse(
        id: EditId,
        edit: Edit,
        rehearsal: Rehearsal,
        world: &impl WorldAccess,
        memory: &std::sync::Arc<Memory>,
        started_ns: u64,
    ) -> Self {
        let edit = Edit {
            entities: None,
            recorder: None,
            updates: None,
            ..edit
        };
        let mut running = Self::new(id, edit, world, memory, started_ns);
        running.rehearsal = Some(Box::new(rehearsal));
        running
    }

    /// Notes what a chunk would change. With too much of it the rehearsal ends.
    pub(super) fn note<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        world: &mut impl WorldAccess,
        column: Column,
    ) {
        let operation = self.operation.as_deref();
        let rehearsal = self.rehearsal.as_mut();
        let fits = rehearsal.is_none_or(|r| r.note(&column, operation));
        self.queued_units -= column.units_left();
        self.written(tools, world, column);
        if !fits {
            self.end_early(tools, End::LimitReached);
        }
    }

    /// Gives its memory back and tells what it has found.
    pub fn close_rehearsal<E: Executor>(mut self, tools: &mut Tools<E>) {
        let summary = self.close(tools);
        if let (Some(rehearsal), Some(summary)) = (self.rehearsal, summary) {
            rehearsal.close(&summary.end);
        }
    }
}
