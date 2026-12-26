//! When it is the turn of the entities of an edit.

use super::super::compute::Content;
use super::super::entities::{EntityJob, EntityWork};
use super::super::{End, Executor, Failure};
use super::{Running, Tools};
use crate::common::pos::ChunkPos;
use crate::world::{WorldAccess, WorldError};

impl Running {
    /// Whether later edits have to leave the entities of a chunk alone.
    pub(super) fn holds_entities(&self, chunk: ChunkPos) -> bool {
        self.entities.as_ref().is_some_and(|work| work.holds(chunk))
    }

    /// The work with entities, if it is its turn and not that of the search or the blocks.
    pub(super) fn entities_first(&self) -> Option<&EntityWork> {
        self.entities.as_ref().filter(|work| {
            if self.search.is_some() {
                !work.lets_search()
            } else {
                !work.lets_blocks_change()
            }
        })
    }

    /// Reads, removes or adds the next entities.
    pub fn change_entities<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        world: &mut impl WorldAccess,
    ) -> Result<(), WorldError> {
        let Some(work) = &mut self.entities else {
            return Ok(());
        };
        match work.step(world, &tools.memory, &self.missing) {
            Err(WorldError::NotLoaded(_)) => {
                self.loads = true;
                self.waits_to_read = true;
            }
            result => result?,
        }
        self.go_on_with_entities(tools);
        Ok(())
    }

    /// Takes the entities back after a job.
    pub fn changed_entities<E: Executor>(
        &mut self,
        tools: &mut Tools<E>,
        mut job: EntityJob,
        result: Result<(), Failure>,
    ) {
        self.jobs -= 1;
        self.recorder = job.recorder.take();
        if let Err(failure) = result {
            self.end_early(tools, End::Failed(failure));
        }
        if let Some(work) = &mut self.entities {
            work.done(job, self.end.is_some());
        }
        self.record(tools);
    }

    /// Has the next job for the entities done, if it is time for it.
    pub fn go_on_with_entities<E: Executor>(&mut self, tools: &Tools<E>) {
        let blocks_are_done = self.blocks_are_done();
        let Some(work) = &mut self.entities else {
            return;
        };
        if self.search.is_none() {
            work.search_is_done();
        }
        if work.lets_blocks_change() && blocks_are_done {
            if self.limit_reached {
                work.end();
            } else {
                work.blocks_are_done();
            }
        }
        if self.recorded && self.recorder.is_none() {
            return;
        }
        if let Some(job) = work.job(
            &mut self.recorder,
            self.allowed.as_ref(),
            self.forbidden.as_ref(),
        ) {
            self.jobs += 1;
            tools.run(self.id, self.urgency, || {
                let (job, result) = job.run();
                Content::Entities(Box::new(job), result)
            });
        }
    }
}
