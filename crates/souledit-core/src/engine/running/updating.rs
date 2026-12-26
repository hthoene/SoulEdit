//! When it is the turn of the updates of an edit: after its blocks and its entities.

use super::super::compute::{Column, Content};
use super::super::plan::ChunkArea;
use super::super::updating::{Fetching, Noting};
use super::super::{End, Executor, Updates};
use super::{Running, Tools};
use crate::common::pos::ChunkPos;
use crate::common::section::BlockSet;
use crate::common::state::Direction;
use crate::world::{WorldAccess, WorldError};

impl Running {
    /// Whether updates of this edit may still change something in a chunk.
    pub(super) fn updates_near(&self, chunk: ChunkPos) -> bool {
        let has_updates = self.updates.as_ref().is_some_and(|work| !work.is_over());
        has_updates && self.plan.is_near(chunk)
    }

    /// The chunk whose blocks can get updates now.
    pub(super) fn next_update(&self) -> Option<ChunkPos> {
        self.updates.as_ref()?.next()
    }

    /// Has the blocks of a written chunk noted if they are to get updates, and gives its memory back.
    pub(super) fn note_updates<E: Executor>(&mut self, tools: &mut Tools<E>, column: Column) {
        let is_there = self.end.is_none() && !self.not_loaded.contains(&column.chunk);
        let work = self.updates.as_ref();
        let Some(work) = work.filter(|work| is_there && work.wants(&column)) else {
            return tools.give_column(column);
        };
        let heights = [&self.plan.heights, &self.heights];
        let noting = work.note(column, heights, self.allowed.as_ref());
        self.jobs += 1;
        tools.run(self.id, self.urgency, move || {
            Content::Noted(Box::new(noting.run()))
        });
    }

    /// Takes the job back.
    pub fn noted<E: Executor>(&mut self, tools: &mut Tools<E>, noting: Noting) {
        self.jobs -= 1;
        // Where the edit has changed blocks, nobody asked for those beside protected ones.
        if matches!(noting.what, Updates::Within(_)) {
            self.left_out += noting.left_out;
        }
        tools.give_column(noting.column);
        match (noting.marked, &mut self.updates) {
            (Ok(Some(marked)), Some(work)) => work.noted(marked),
            (Ok(_), _) => {}
            (Err(failure), _) => self.end_early(tools, End::Failed(failure)),
        }
    }

    /// Begins with the updates when it is time, and has the next marks fetched.
    pub fn go_on_with_updates<E: Executor>(&mut self, tools: &Tools<E>) {
        let is_ready = self.updates.as_ref().is_some_and(|work| {
            let has_entities = || self.entities.as_ref().is_some_and(|work| !work.is_over());
            !work.is_noting() || self.blocks_are_done() && !has_entities()
        });
        let Some(work) = self.updates.as_mut().filter(|_| is_ready) else {
            return;
        };
        if work.is_noting() && work.begin() {
            self.limit_reached = true;
        }
        while let Some(fetching) = work.fetch(&self.heights, self.allowed.as_ref()) {
            self.jobs += 1;
            tools.run(self.id, self.urgency, move || {
                Content::Fetched(Box::new(fetching.run()))
            });
        }
    }

    /// Takes the job back.
    pub fn fetched<E: Executor>(&mut self, tools: &mut Tools<E>, fetching: Fetching) {
        self.jobs -= 1;
        let result = self.updates.as_mut().map(|work| work.fetched(fetching));
        if let Some(Err(failure)) = result {
            self.end_early(tools, End::Failed(failure));
        }
    }

    /// Runs updates for as many blocks of the next chunk as fit into the time, once it and those
    /// around it are loaded.
    pub fn update<E: Executor>(
        &mut self,
        tools: &Tools<E>,
        world: &mut impl WorldAccess,
        left_ns: u64,
    ) -> Result<(), WorldError> {
        let Some((work, chunk)) = self.updates.as_mut().and_then(|work| {
            let chunk = work.next()?;
            Some((work, chunk))
        }) else {
            return Ok(());
        };
        let around = ChunkArea::around(chunk, 1);
        let is_missing = |at: &ChunkPos| self.missing.contains(at);
        if around
            .iter()
            .any(|at| !is_missing(&at) && !world.is_loaded(at))
        {
            self.loads = true;
            self.waits_to_read = true;
            return Ok(());
        }
        let not_loaded = &mut self.not_loaded;
        if let Some(chunks) = work.marks() {
            chunks.retain_mut(|(chunk, marks)| {
                if is_missing(chunk) {
                    not_loaded.insert(*chunk);
                    return false;
                }
                for to in Direction::ALL {
                    let [x, _, z] = to.offset();
                    let beside = ChunkPos::new(chunk.x + x, chunk.z + z);
                    if beside == *chunk || !is_missing(&beside) {
                        continue;
                    }
                    for (_, marks) in &mut *marks {
                        // The last blocks before it: those that a step takes out of the chunk.
                        let edge = marks.leaving(to).leaving(to.opposite());
                        if !edge.is_empty() {
                            marks.subtract(&edge);
                            not_loaded.insert(beside);
                        }
                    }
                }
                marks.retain(|(_, marks): &(i32, BlockSet)| !marks.is_empty());
                !marks.is_empty()
            });
        }
        let Some((kind, chunk, batch)) = work.batch(left_ns) else {
            return Ok(());
        };
        let before = tools.executor.now_ns();
        if !batch.is_empty() {
            world.update(chunk, &batch, kind)?;
        }
        work.done(&batch, tools.executor.now_ns() - before);
        Ok(())
    }
}
