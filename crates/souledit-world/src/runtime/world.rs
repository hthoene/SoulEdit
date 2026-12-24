//! The edits of one world.

use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Instant;

use souledit_core::common::pos::ChunkPos;
use souledit_core::common::state::StateSet;
use souledit_core::engine::{
    Edit, EditId, End, Engine, Executor, Failure, Memory, Piece, Progress, SessionId, Settings,
    Summary, Urgency,
};
use souledit_core::world::WorldError;
use soulkit::command::Sender;
use soulkit_server::sdk::{Ctx, Result, WorldHandle, error};

use super::board::{Board, Meter};
use super::{Listener, Start};
use crate::world::{Arrivals, Buffers, LiveWorld};
use soulkit_server::{Background, by_target};

/// Ticks between two reports of progress.
const PROGRESS_TICKS: u32 = 20;

/// The engine of a world with everything around it.
#[derive(Debug)]
pub struct WorldEdits {
    pub world: WorldHandle,
    arrivals: Arc<Arrivals>,
    board: Arc<Board>,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    inbox: Vec<Message>,
    /// Away while a slice works with it, so that no lock is held during calls into the server.
    home: Option<Box<Home>>,
    /// Whether a task runs every tick.
    awake: bool,
    /// The world is no longer loaded; its owner runs nothing any more.
    gone: bool,
}

#[derive(Debug)]
struct Home {
    engine: Engine<Worker>,
    buffers: Buffers,
    /// Whose edit it is and who hears of it.
    listeners: HashMap<EditId, (Sender, Box<dyn Listener>)>,
    /// Who wants to reserve chunks and has no answer yet.
    reserving: Vec<(Vec<ChunkPos>, mpsc::Sender<Vec<ChunkPos>>)>,
    meter: Meter,
    slices: u32,
}

#[derive(Debug)]
pub enum Message {
    Start(SessionId, Start, Box<dyn Listener>),
    Cancel(SessionId),
    End(End),
    /// Answers which of the chunks no edit needs, and keeps new edits away from those.
    Reserve(Vec<ChunkPos>, mpsc::Sender<Vec<ChunkPos>>),
    /// Ends that.
    Release,
}

/// An edit that is over, with its listener.
pub type Over = (SessionId, Box<dyn Listener>, Summary);

/// What a slice left behind.
#[derive(Debug)]
pub struct Slice {
    /// Whether another one has to follow.
    pub again: bool,
    pub over: Vec<Over>,
}

/// The background workers as the engine calls them.
#[derive(Debug)]
struct Worker {
    background: Background,
    /// The beginning of the clock.
    started: Instant,
    edits: Weak<WorldEdits>,
}

impl Executor for Worker {
    const PIECE: Piece = by_target(Piece::Column, Piece::Section);

    fn workers(&self) -> usize {
        self.background.workers()
    }

    fn run(&self, urgency: Urgency, job: impl FnOnce() + Send + 'static) {
        if urgency == Urgency::Bulk {
            return self.background.run(false, job);
        }
        let mut job = Some(job);
        self.run_pieces(urgency, move |_| {
            if let Some(job) = job.take() {
                job();
            }
            false
        });
    }

    fn run_pieces(&self, urgency: Urgency, mut job: impl FnMut(u64) -> bool + Send + 'static) {
        if urgency == Urgency::Bulk {
            return self.background.run_pieces(false, job);
        }
        let edits = Weak::clone(&self.edits);
        self.background.run_pieces(true, move |last_ns| {
            let has_more = job(last_ns);
            if !has_more && let Some(edits) = edits.upgrade() {
                edits.settle();
            }
            has_more
        });
    }

    fn help(&self) -> bool {
        self.background.help()
    }

    fn now_ns(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}

impl WorldEdits {
    pub fn new(
        world: WorldHandle,
        background: Background,
        memory: Arc<Memory>,
        settings: Settings,
        board: Arc<Board>,
    ) -> Arc<Self> {
        Arc::new_cyclic(|edits| Self {
            world,
            arrivals: Arc::default(),
            board,
            state: Mutex::new(State {
                inbox: Vec::new(),
                home: Some(Box::new(Home {
                    engine: Engine::new(
                        Worker {
                            background,
                            started: Instant::now(),
                            edits: Weak::clone(edits),
                        },
                        memory,
                        settings,
                    ),
                    buffers: Buffers::default(),
                    listeners: HashMap::new(),
                    reserving: Vec::new(),
                    meter: Meter::new(0),
                    slices: 0,
                })),
                awake: false,
                gone: false,
            }),
        })
    }

    /// Leaves a message for the next slice. Answers whether the caller has to start the task.
    pub fn tell(&self, message: Message) -> bool {
        let mut state = self.state();
        state.inbox.push(message);
        !std::mem::replace(&mut state.awake, true)
    }

    /// The world is unloaded: what follows runs without it.
    pub fn leave(&self) {
        self.state().gone = true;
    }

    pub fn is_gone(&self) -> bool {
        self.state().gone
    }

    /// The work of a tick. Without a context only results are taken and ended edits closed.
    pub fn slice(
        &self,
        ctx: Option<&Ctx<'_>>,
        with_data: &StateSet,
        waiting: impl Fn(SessionId) -> usize,
    ) -> Slice {
        let mut state = self.state();
        let Some(mut home) = state.home.take() else {
            // Another thread works with it.
            let again = true;
            let over = Vec::new();
            return Slice { again, over };
        };
        let inbox = std::mem::take(&mut state.inbox);
        drop(state);

        let start = Instant::now();
        home.meter.begin(start, home.engine.changed());
        for message in inbox {
            home.take(message);
        }
        match ctx.map(|ctx| home.work(ctx, self, with_data)) {
            Some(Ok(())) => {}
            Some(Err(e)) => {
                error!("the edits of a world end: {e}");
                let failure = Failure::World(WorldError::Unloaded);
                home.engine.end_all(&End::Failed(failure));
            }
            None => home.engine.settle(),
        }
        home.report_progress(waiting);
        let over = home.take_over();
        let idle = home.engine.is_idle();
        if idle {
            home.buffers = Buffers::default();
        }
        let is_told = home.write_to(&self.board, self.world, start);

        let mut state = self.state();
        state.home = Some(home);
        // The board must not keep edits that are over.
        state.awake = !idle || !is_told || !state.inbox.is_empty();
        Slice {
            again: state.awake,
            over,
        }
    }

    /// Reads what interactive edits need, so that they are computed before the next slice.
    pub fn read_now(&self, ctx: &Ctx<'_>, with_data: &StateSet) {
        let mut state = self.state();
        if state.gone {
            return;
        }
        let Some(mut home) = state.home.take() else {
            return;
        };
        let inbox = std::mem::take(&mut state.inbox);
        drop(state);

        let start = Instant::now();
        for message in inbox {
            home.take(message);
        }
        // The slice that follows finds the same fault and ends the edits.
        if let Ok(mut world) = LiveWorld::new(
            ctx,
            self.world,
            with_data,
            &mut home.buffers,
            &self.arrivals,
        ) {
            home.engine.read_interactive(&mut world);
        }
        // What is computed by now found nobody to take it.
        home.engine.settle();
        home.meter.add(start.elapsed());
        self.state().home = Some(home);
    }

    /// Passes on what an interactive edit has computed, to the history, so that this does not
    /// wait for a slice. If a slice is at work, that one does it.
    fn settle(&self) {
        let Some(mut home) = self.state().home.take() else {
            return;
        };
        home.engine.settle();
        self.state().home = Some(home);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Home {
    fn take(&mut self, message: Message) {
        match message {
            Message::Start(session, start, listener) => {
                let whose = start.whose;
                let id = self.engine.submit(Edit {
                    session,
                    urgency: start.urgency,
                    operation: start.operation,
                    entities: start.entities,
                    limit: start.limit,
                    generate: start.generate,
                    allowed: start.allowed,
                    breaker: start.breaker,
                    recorder: start.recorder,
                });
                self.listeners.insert(id, (whose, listener));
            }
            Message::Cancel(session) => self.engine.cancel(session),
            Message::End(end) => self.engine.end_all(&end),
            Message::Reserve(chunks, answer) => self.reserving.push((chunks, answer)),
            Message::Release => self.engine.release(),
        }
    }

    fn work(&mut self, ctx: &Ctx<'_>, edits: &WorldEdits, with_data: &StateSet) -> Result<()> {
        let left = ctx.world(edits.world).tick_time_left()?;
        let mut world = LiveWorld::new(
            ctx,
            edits.world,
            with_data,
            &mut self.buffers,
            &edits.arrivals,
        )?;
        for (chunks, answer) in self.reserving.drain(..) {
            // Whoever has asked may have given up.
            if answer
                .send(self.engine.reserve(&mut world, chunks))
                .is_err()
            {
                self.engine.release();
            }
        }
        self.engine
            .slice(&mut world, u64::try_from(left.as_nanos()).unwrap_or(0));
        Ok(())
    }

    /// Tells the board what the edits do after a slice that began at `start`. Answers whether it
    /// could.
    fn write_to(&mut self, board: &Board, world: WorldHandle, start: Instant) -> bool {
        let rates = self.meter.end(start.elapsed());
        let is_idle = self.engine.is_idle();
        if is_idle {
            self.meter = Meter::new(self.engine.changed());
        }
        let edits = self.engine.progress().filter_map(|progress| {
            let (whose, _) = self.listeners.get(&progress.id)?;
            Some((*whose, progress))
        });
        board.write(world, edits, (!is_idle).then_some(rates))
    }

    fn report_progress(&mut self, waiting: impl Fn(SessionId) -> usize) {
        self.slices = self.slices.wrapping_add(1);
        if !self.slices.is_multiple_of(PROGRESS_TICKS) {
            return;
        }
        let running: Vec<Progress> = self.engine.progress().collect();
        for progress in running {
            if let Some((_, listener)) = self.listeners.get_mut(&progress.id) {
                listener.progress(&progress, waiting(progress.session));
            }
        }
    }

    fn take_over(&mut self) -> Vec<Over> {
        let finished = self.engine.take_finished().into_iter();
        finished
            .filter_map(|edit| {
                let (_, listener) = self.listeners.remove(&edit.id)?;
                Some((edit.session, listener, edit.summary))
            })
            .collect()
    }
}
