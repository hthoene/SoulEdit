//! The engine of a world: which edit does what in the time a tick has for it.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use super::budget::{Budget, Cost};
use super::compute::{Content, Report};
use super::loading::{AHEAD, Loading};
use super::running::{Running, Step, Tools};
use super::{
    Edit, EditId, End, Executor, Failure, Finished, Memory, Progress, SessionId, Settings, Summary,
    Urgency,
};
use crate::common::section::SectionPool;
use crate::world::WorldAccess;

/// Buffers kept for the next chunks while there is work: 8 MiB.
const POOL_SECTIONS: usize = 1024;

/// All edits of a world.
#[derive(Debug)]
pub struct Engine<E> {
    tools: Tools<E>,
    reports: Receiver<Report>,
    budget: Budget,
    /// Edits that start with the next slice.
    new: Vec<(EditId, Edit)>,
    /// The earlier one goes first where two of them need the same chunk. So an edit only ever
    /// waits for those before it, and never two for each other.
    running: Vec<Running>,
    finished: Vec<Finished>,
    next_id: u64,
}

impl<E: Executor> Engine<E> {
    /// An engine without work.
    pub fn new(executor: E, memory: Arc<Memory>, settings: Settings) -> Self {
        let (sender, reports) = channel();
        Self {
            tools: Tools {
                executor,
                reports: sender,
                pool: SectionPool::new(POOL_SECTIONS),
                memory,
                cost: Cost::new(),
                loading: Loading::new::<E>(),
            },
            reports,
            budget: Budget::new(settings),
            new: Vec::new(),
            running: Vec::new(),
            finished: Vec::new(),
            next_id: 0,
        }
    }

    /// Takes an edit. It starts with the next slice.
    pub fn submit(&mut self, edit: Edit) -> EditId {
        let id = EditId(self.next_id);
        self.next_id += 1;
        self.new.push((id, edit));
        id
    }

    /// Ends the edits of a session.
    pub fn cancel(&mut self, session: SessionId) {
        self.end(&End::Cancelled, |of| of == session);
    }

    /// Ends all edits, because the server stops or the world is gone. The jobs still have to come
    /// back: call [`settle`](Self::settle) until nothing is left.
    pub fn end_all(&mut self, end: &End) {
        self.end(end, |_| true);
    }

    fn end(&mut self, end: &End, of: impl Fn(SessionId) -> bool) {
        for (id, edit) in self.new.extract_if(.., |(_, edit)| of(edit.session)) {
            self.finished.push(Finished {
                id,
                session: edit.session,
                summary: Summary {
                    end: end.clone(),
                    changed: 0,
                    entities: 0,
                    left_out: 0,
                    not_loaded: 0,
                    took_ns: 0,
                },
            });
        }
        for edit in &mut self.running {
            if of(edit.session) {
                edit.end_early(&mut self.tools, end.clone());
            }
        }
        self.close();
    }

    /// Whether there is nothing to do, so that no slice is needed.
    pub fn is_idle(&self) -> bool {
        self.new.is_empty() && self.running.is_empty()
    }

    /// The edits that ended since the last call.
    pub fn take_finished(&mut self) -> Vec<Finished> {
        std::mem::take(&mut self.finished)
    }

    /// How far the running edits are.
    pub fn progress(&self) -> impl Iterator<Item = Progress> + '_ {
        let now = self.tools.executor.now_ns();
        self.running.iter().map(move |edit| edit.progress(now))
    }

    /// The work of a tick. `last_tick_ns` is the length of the tick before.
    pub fn slice(&mut self, world: &mut impl WorldAccess, last_tick_ns: u64) {
        let start = self.tools.executor.now_ns();
        let budget = self.budget.after_tick(last_tick_ns);
        self.start_new(world);
        let missing = self.tools.loading.collect(world);
        for edit in &mut self.running {
            edit.try_again(&missing);
        }
        // However many brushes there are, the others keep a quarter.
        let bulk = self
            .running
            .iter()
            .any(|edit| edit.urgency == Urgency::Bulk);
        let urgent = if bulk { budget / 4 * 3 } else { budget };
        self.work(world, Urgency::Interactive, start + urgent);
        self.work(world, Urgency::Bulk, start + budget);
        self.request(world);
        self.settle();
        if self.is_idle() {
            self.tools.loading.release_all(world);
        }
    }

    /// Asks for the chunks that the edits need next and that are not loaded.
    fn request(&mut self, world: &mut impl WorldAccess) {
        let loading = self.running.iter().filter(|edit| edit.loads);
        let share = (AHEAD / loading.clone().count().max(1)).max(1);
        for edit in loading {
            edit.request(&mut self.tools.loading, world, share);
        }
    }

    /// Starts interactive edits at once and reads what they need, so that they are computed when
    /// the next slice comes. For the event in which they were ordered; writes nothing.
    pub fn read_interactive(&mut self, world: &mut impl WorldAccess) {
        self.start_new(world);
        for at in 0..self.running.len() {
            while self.running[at].urgency == Urgency::Interactive
                && self.next_step(at) == Some(Step::Read)
            {
                self.step(at, Step::Read, world, 0);
            }
        }
    }

    /// Takes the results of jobs and closes edits that are over, without a world.
    pub fn settle(&mut self) {
        self.collect();
        self.close();
        if self.is_idle() {
            self.tools.pool = SectionPool::new(POOL_SECTIONS);
        }
    }

    fn start_new(&mut self, world: &impl WorldAccess) {
        for (id, edit) in std::mem::take(&mut self.new) {
            self.start(Running::new(
                id,
                edit,
                world,
                &self.tools.memory,
                self.tools.executor.now_ns(),
            ));
        }
    }

    fn start(&mut self, mut edit: Running) {
        let others = self
            .running
            .iter()
            .filter(|other| other.urgency == edit.urgency);
        edit.spent_ns = others.map(|other| other.spent_ns).min().unwrap_or(0);
        let mut place = self.running.len();
        if edit.urgency == Urgency::Interactive {
            // It goes before a larger edit that has not come to its chunks yet: before all of its
            // chunks or none, so the order stays one line.
            let chunks = edit.all_chunks();
            while place > 0 && self.running[place - 1].lets_pass(&chunks) {
                place -= 1;
            }
        }
        self.running.insert(place, edit);
    }

    fn next_step(&self, at: usize) -> Option<Step> {
        let (earlier, rest) = self.running.split_at(at);
        let bulk = self
            .running
            .iter()
            .filter(|edit| edit.urgency == Urgency::Bulk);
        let ahead_ns = self.budget.ahead_ns() / (bulk.count() as u64).max(1);
        rest.first()?
            .next_step(earlier, ahead_ns, &self.tools.memory, &self.tools.cost)
    }

    /// Lets the edits of one urgency take turns until the time is over or nothing can be done.
    fn work(&mut self, world: &mut impl WorldAccess, urgency: Urgency, until: u64) {
        loop {
            self.collect();
            let now = self.tools.executor.now_ns();
            if now >= until {
                return;
            }
            let steps = (0..self.running.len())
                .filter(|&at| self.running[at].urgency == urgency)
                .filter_map(|at| Some((at, self.next_step(at)?)));
            let Some((at, step)) = steps.min_by_key(|&(at, _)| self.running[at].spent_ns) else {
                return;
            };
            self.step(at, step, world, until - now);
            self.running[at].spent_ns += self.tools.executor.now_ns() - now;
        }
    }

    fn step(&mut self, at: usize, step: Step, world: &mut impl WorldAccess, left_ns: u64) {
        let edit = &mut self.running[at];
        let result = match step {
            Step::Read => edit.read(&mut self.tools, world),
            Step::Write => edit.write(&mut self.tools, world, left_ns),
            Step::Entities => edit.change_entities(&mut self.tools, world),
        };
        if let Err(error) = result {
            edit.end_early(&mut self.tools, End::Failed(Failure::World(error)));
        }
    }

    fn collect(&mut self) {
        while let Ok(Report { edit: id, content }) = self.reports.try_recv() {
            // An edit stays until all its jobs are back.
            let Some(at) = self.running.iter().position(|edit| edit.id == id) else {
                continue;
            };
            let edit = &mut self.running[at];
            match content {
                Content::Searched(search, step) => {
                    edit.searched(&mut self.tools, *search, step);
                }
                Content::Computed(computed) => edit.computed(&mut self.tools, *computed),
                Content::Packed(packing) => edit.packed(&mut self.tools, *packing),
                Content::Recorded(record, result) => {
                    edit.recorded(&mut self.tools, *record, result);
                }
                Content::Entities(job, result) => {
                    edit.changed_entities(&mut self.tools, *job, result);
                }
                Content::Closed(summary) => self.finish(at, summary),
            }
        }
        for edit in &mut self.running {
            edit.go_on_with_entities(&self.tools);
        }
    }

    fn close(&mut self) {
        for at in (0..self.running.len()).rev() {
            if self.running[at].is_over()
                && let Some(summary) = self.running[at].close(&mut self.tools)
            {
                self.finish(at, summary);
            }
        }
    }

    fn finish(&mut self, at: usize, summary: Summary) {
        let Running { id, session, .. } = self.running.remove(at);
        self.finished.push(Finished {
            id,
            session,
            summary,
        });
    }
}
