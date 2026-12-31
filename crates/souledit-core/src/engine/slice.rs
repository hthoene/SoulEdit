//! The engine of a world: which edit does what in the time a tick has for it.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use super::budget::{Budget, Cost};
use super::compute::{Content, Report};
use super::loading::{AHEAD, Loading};
use super::plan::retain_unused;
use super::running::{Running, Step, Tools};
use super::{
    Edit, EditId, End, Executor, Failure, Finished, Memory, Piece, Progress, Rehearsal, SessionId,
    Settings, Summary, Urgency,
};
use crate::common::pos::ChunkPos;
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
    /// Rehearsals that start with the next slice.
    new_rehearsals: Vec<(EditId, Edit, Rehearsal)>,
    /// At most one of each session that is not called off. They come after all edits, and no edit
    /// waits for them.
    rehearsals: Vec<Running>,
    /// Chunks that somebody else works on. New edits that need one of them wait.
    reserved: Vec<ChunkPos>,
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
                changed: 0,
            },
            reports,
            budget: Budget::new(settings),
            new: Vec::new(),
            running: Vec::new(),
            new_rehearsals: Vec::new(),
            rehearsals: Vec::new(),
            reserved: Vec::new(),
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

    /// Finds out what an edit would change if it came after all others so far. It changes nothing,
    /// and nobody else hears of it. An earlier rehearsal of the session is called off.
    pub fn rehearse(&mut self, edit: Edit, rehearsal: Rehearsal) {
        self.stop_rehearsing(edit.session);
        let id = EditId(self.next_id);
        self.next_id += 1;
        self.new_rehearsals.push((id, edit, rehearsal));
    }

    /// Calls the rehearsal of a session off.
    pub fn stop_rehearsing(&mut self, session: SessionId) {
        self.new_rehearsals
            .retain(|(_, edit, _)| edit.session != session);
        for edit in &mut self.rehearsals {
            if edit.session == session {
                edit.end_early(&mut self.tools, End::Cancelled);
            }
        }
    }

    /// Keeps the chunks that no edit needs for somebody else and answers which these are. Edits that
    /// come later and need one of them wait for [`release`](Self::release). Only one reservation
    /// at a time.
    pub fn reserve(
        &mut self,
        world: &mut impl WorldAccess,
        mut chunks: Vec<ChunkPos>,
    ) -> Vec<ChunkPos> {
        chunks.retain(|&chunk| !self.running.iter().any(|edit| edit.uses(chunk)));
        for (_, edit) in &self.new {
            retain_unused(&edit.operation, edit.updates.is_some(), &mut chunks);
        }
        // An edit that is over may have left them loaded.
        for &chunk in &chunks {
            self.tools.loading.give_up(world, chunk);
        }
        self.reserved.clone_from(&chunks);
        chunks
    }

    /// The reserved chunks are free again.
    pub fn release(&mut self) {
        self.reserved = Vec::new();
    }

    /// Whether an edit has to wait for the reserved chunks.
    fn has_to_wait(&self, edit: &Edit) -> bool {
        if self.reserved.is_empty() {
            return false;
        }
        let mut free = self.reserved.clone();
        retain_unused(&edit.operation, edit.updates.is_some(), &mut free);
        free.len() < self.reserved.len()
    }

    /// Ends the edits of a session.
    pub fn cancel(&mut self, session: SessionId) {
        self.end(&End::Cancelled, |_, of| of == session);
    }

    /// Ends one edit and no other of its session. Nothing happens if it is over.
    pub fn cancel_one(&mut self, edit: EditId) {
        self.end(&End::Cancelled, |id, _| id == edit);
    }

    /// Ends all edits, because the server stops or the world is gone. The jobs still have to come
    /// back: call [`settle`](Self::settle) until nothing is left.
    pub fn end_all(&mut self, end: &End) {
        self.new_rehearsals.clear();
        for edit in &mut self.rehearsals {
            edit.end_early(&mut self.tools, end.clone());
        }
        self.end(end, |_, _| true);
    }

    fn end(&mut self, end: &End, of: impl Fn(EditId, SessionId) -> bool) {
        for (id, edit) in self.new.extract_if(.., |(id, edit)| of(*id, edit.session)) {
            self.finished.push(Finished {
                id,
                session: edit.session,
                summary: Summary {
                    end: end.clone(),
                    changed: 0,
                    updated: 0,
                    entities: 0,
                    left_out: 0,
                    not_loaded: 0,
                    unpaid: Vec::new(),
                    took_ns: 0,
                },
            });
        }
        for edit in &mut self.running {
            if of(edit.id, edit.session) {
                edit.end_early(&mut self.tools, end.clone());
            }
        }
        self.close();
    }

    /// Whether there is nothing to do, so that no slice is needed.
    pub fn is_idle(&self) -> bool {
        self.new.is_empty()
            && self.running.is_empty()
            && self.new_rehearsals.is_empty()
            && self.rehearsals.is_empty()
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

    /// The blocks that all edits have changed so far, also those that are over.
    pub const fn changed(&self) -> u64 {
        self.tools.changed
    }

    /// The work of a tick, of which the server has `left_ns` to give away.
    pub fn slice(&mut self, world: &mut impl WorldAccess, left_ns: u64) {
        let budget = self.budget.for_tick(left_ns);
        self.start_new(world);
        self.start_rehearsals(world);
        let missing = self.tools.loading.collect(world);
        for edit in self.running.iter_mut().chain(&mut self.rehearsals) {
            edit.try_again(&missing);
            edit.go_on(&self.tools);
        }
        self.pass_again();
        self.work(world, budget);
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
        let start = self.tools.executor.now_ns();
        loop {
            self.collect();
            self.start_new(world);
            // Behind them come the edits that have to compute something out of turn for them.
            for at in 0..self.running.len() {
                while let Some(step) = self.next_step(at)
                    && (step == Step::ReadEarly
                        || step == Step::Read && self.running[at].urgency == Urgency::Interactive)
                {
                    self.step(at, step, world, 0);
                }
            }
            // The rest is done when the event is over.
            let spent = self.tools.executor.now_ns() - start;
            if spent >= self.budget.least_urgent_ns() || !self.help() {
                return;
            }
        }
    }

    /// Where no job runs while the engine works, does a part of what interactive edits wait for.
    /// That can be a job of a bulk edit, such as its recording. Answers whether it did something.
    fn help(&self) -> bool {
        let is_urgent = |edit: &Running| edit.urgency == Urgency::Interactive;
        E::PIECE == Piece::Section
            && self.running.iter().any(is_urgent)
            && self.tools.executor.help()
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
            if self.has_to_wait(&edit) {
                self.new.push((id, edit));
                continue;
            }
            self.start(Running::new(
                id,
                edit,
                world,
                &self.tools.memory,
                self.tools.executor.now_ns(),
            ));
        }
    }

    /// Starts the rehearsals. A chunk that somebody else works on is as good as not loaded.
    fn start_rehearsals(&mut self, world: &impl WorldAccess) {
        for (id, edit, rehearsal) in self.new_rehearsals.drain(..) {
            let (memory, now) = (&self.tools.memory, self.tools.executor.now_ns());
            let rehearsal = Running::rehearse(id, edit, rehearsal, world, memory, now);
            self.rehearsals.push(rehearsal);
        }
    }

    fn start(&mut self, mut edit: Running) {
        let others = self
            .running
            .iter()
            .filter(|other| other.urgency == edit.urgency);
        edit.spent_ns = others.map(|other| other.spent_ns).min().unwrap_or(0);
        self.place(edit, self.running.len());
    }

    /// Puts an edit at a place, an interactive one before the larger edits there that let it pass.
    fn place(&mut self, mut edit: Running, mut place: usize) {
        if edit.urgency == Urgency::Interactive {
            let chunks = edit.all_chunks();
            while let Some((other, earlier)) = self.running[..place].split_last_mut()
                && let Some(way) = other.way_for(&edit, &chunks, earlier)
            {
                other.let_pass(&mut self.tools, &mut edit, &chunks, way);
                place -= 1;
            }
        }
        self.running.insert(place, edit);
    }

    /// Lets interactive edits try once more that could not pass before.
    fn pass_again(&mut self) {
        for at in 1..self.running.len() {
            if self.running[at].may_pass_now() {
                let edit = self.running.remove(at);
                self.place(edit, at);
            }
        }
    }

    /// The next step of an edit, or of a rehearsal behind all of them.
    fn next_step(&self, at: usize) -> Option<Step> {
        let Tools { memory, cost, .. } = &self.tools;
        if let Some(at) = at.checked_sub(self.running.len()) {
            let edit = self.rehearsals.get(at)?;
            return edit.next_step(&self.running, &[], self.budget.ahead_ns(), memory, cost);
        }
        let (earlier, rest) = self.running.split_at(at);
        let (edit, later) = rest.split_first()?;
        let bulk = self
            .running
            .iter()
            .filter(|edit| edit.urgency == Urgency::Bulk);
        let ahead_ns = self.budget.ahead_ns() / (bulk.count() as u64).max(1);
        edit.next_step(earlier, later, ahead_ns, memory, cost)
    }

    /// Lets the edits take turns until the time is over or nothing can be done: first the
    /// interactive ones and what they wait for.
    fn work(&mut self, world: &mut impl WorldAccess, budget: u64) {
        // However many brushes there are, the others keep a quarter.
        let has_bulk = self.running.iter().any(|e| e.urgency == Urgency::Bulk);
        let share = if has_bulk { budget / 4 * 3 } else { budget };
        let urgent = share.max(self.budget.least_urgent_ns());
        // After slow ticks the interactive ones may take more than the whole budget.
        let least = if urgent > share { budget - share } else { 0 };
        let (mut urgent_spent, mut bulk_spent) = (0, 0);
        loop {
            self.collect();
            let now = self.tools.executor.now_ns();
            let urgent_left = urgent.saturating_sub(urgent_spent);
            let bulk_left = budget.saturating_sub(urgent_spent).max(least);
            let bulk_left = bulk_left.saturating_sub(bulk_spent);
            let edits = self.running.iter().chain(&self.rehearsals).enumerate();
            let steps = edits.filter_map(|(at, edit)| {
                let step = self.next_step(at)?;
                let is_rehearsal = at >= self.running.len();
                let is_urgent =
                    is_rehearsal || edit.urgency == Urgency::Interactive || step == Step::ReadEarly;
                let left = if is_urgent { urgent_left } else { bulk_left };
                let order = (!is_urgent, is_rehearsal, edit.spent_ns);
                (left > 0).then_some((order, (at, step, is_urgent)))
            });
            let next = steps.min_by_key(|&(order, _)| order).map(|(_, next)| next);
            if urgent_left > 0 && !next.is_some_and(|(_, _, is_urgent)| is_urgent) && self.help() {
                urgent_spent += self.tools.executor.now_ns() - now;
                continue;
            }
            let Some((at, step, is_urgent)) = next else {
                return;
            };
            let (left, spent) = if is_urgent {
                (urgent_left, &mut urgent_spent)
            } else {
                (bulk_left, &mut bulk_spent)
            };
            self.step(at, step, world, left);
            let took = self.tools.executor.now_ns() - now;
            *spent += took;
            let mut edits = self.running.iter_mut().chain(&mut self.rehearsals);
            if let Some(edit) = edits.nth(at) {
                edit.spent_ns += took;
            }
        }
    }

    fn step(&mut self, at: usize, step: Step, world: &mut impl WorldAccess, left_ns: u64) {
        let tools = &mut self.tools;
        let rest = match at.checked_sub(self.running.len()) {
            // No edit comes after a rehearsal, and another one does not matter to it.
            Some(at) => self.rehearsals.get_mut(at..=at),
            None => self.running.get_mut(at..),
        };
        let Some((mut edit, later)) = rest.and_then(<[_]>::split_first_mut) else {
            return;
        };
        let result = match step {
            Step::Read | Step::ReadEarly => edit.read(tools, world, later, step),
            Step::Entities => edit.change_entities(tools, world),
            Step::Update => edit.update(tools, world, left_ns),
            Step::Relight => edit.relight(world),
            Step::Write => {
                let next = edit.next_heights().filter(|_| edit.is_guest);
                let host = next.and_then(|(chunk, heights)| {
                    let mut others = later.iter_mut();
                    let host = others.find(|other| other.comes_before(chunk, &heights))?;
                    Some((host, chunk, heights))
                });
                if let Some((host, chunk, heights)) = host {
                    edit = host;
                    edit.write_early(tools, world, (chunk, &heights), left_ns)
                } else {
                    edit.write(tools, world, left_ns)
                }
            }
        };
        if let Err(error) = result {
            edit.end_early(tools, End::Failed(Failure::World(error)));
        }
    }

    fn collect(&mut self) {
        while let Ok(Report { edit: id, content }) = self.reports.try_recv() {
            // An edit stays until all its jobs are back.
            let mut edits = self
                .running
                .iter_mut()
                .chain(&mut self.rehearsals)
                .enumerate();
            let Some((at, edit)) = edits.find(|(_, edit)| edit.id == id) else {
                continue;
            };
            match content {
                Content::Searched(search) => edit.searched(&mut self.tools, *search),
                Content::Computed(computed) => edit.computed(&mut self.tools, *computed),
                Content::PutOff(compute) => edit.put_off(&mut self.tools, *compute),
                Content::Packed(packing) => edit.packed(&mut self.tools, *packing),
                Content::Recorded(record) => edit.recorded(&mut self.tools, *record),
                Content::Paid(items) => edit.paid(&mut self.tools, items),
                Content::Shared(share) => edit.shared(&mut self.tools, *share),
                Content::Entities(job, result) => {
                    edit.changed_entities(&mut self.tools, *job, result);
                }
                Content::Noted(noting) => edit.noted(&mut self.tools, *noting),
                Content::Fetched(fetching) => edit.fetched(&mut self.tools, *fetching),
                Content::Closed(summary) => self.finish(at, summary),
            }
        }
        for edit in &mut self.running {
            edit.go_on_with_entities(&self.tools);
            edit.go_on_with_updates(&self.tools);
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
        for edit in self.rehearsals.extract_if(.., |edit| edit.is_over()) {
            edit.close_rehearsal(&mut self.tools);
        }
    }

    fn finish(&mut self, at: usize, summary: Summary) {
        let Running { id, session, .. } = self.running.remove(at);
        for edit in &mut self.running {
            edit.say_goodbye(id);
        }
        self.finished.push(Finished {
            id,
            session,
            summary,
        });
    }
}
