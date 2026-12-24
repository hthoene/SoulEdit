//! All edits of the server.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use souledit_core::common::pos::ChunkPos;
use souledit_core::common::state::StateSet;
use souledit_core::common::storage::Folder;
use souledit_core::engine::{
    End, Failure, Memory, Progress, SessionId, Sessions, Settings, Summary, retain_unused,
};
use souledit_core::world::WorldError;
use soulkit::command::Sender;
use soulkit_server::Background;
use soulkit_server::sdk::{Ctx, Owner, WorldHandle, error, scheduler};
use soulkit_server::target::by_target;

use super::board::Board;
use super::world::{Message, Over, WorldEdits};
use super::{Listener, Order, Start, Work, WorldActivity};

/// The longest that a stop waits for running jobs.
const STOP_WAIT: Duration = Duration::from_secs(2);

/// How long a worker stays with a task before others get their turn. While the WASM build works,
/// the worlds wait.
const SLICE: Duration = by_target(Duration::from_millis(20), Duration::from_millis(2));

/// How the edits of the server share its time and memory.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Background workers.
    pub workers: usize,
    /// The most memory that all edits hold together.
    pub memory_bytes: usize,
    /// The time per tick.
    pub settings: Settings,
}

/// How often somebody who waits for a world looks whether the server stops.
const PATIENCE: Duration = Duration::from_millis(500);

/// Chunks of a world that no edit touches until this is dropped. Edits that need one of them wait.
#[derive(Debug)]
pub struct Reservation {
    edits: Edits,
    world: Arc<WorldEdits>,
    /// The chunks, some of those that were asked for: no edit runs or waits there.
    pub chunks: Vec<ChunkPos>,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.edits.tell(&self.world, Message::Release);
    }
}

/// Takes orders and runs them. Clones share the same edits.
#[derive(Clone, Debug)]
pub struct Edits(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    background: Background,
    memory: Arc<Memory>,
    settings: Settings,
    /// The states that have a block entity.
    with_data: StateSet,
    sessions: Mutex<Sessions<Order>>,
    /// Sessions whose edit is being prepared. Cancelling takes them out.
    preparing: Mutex<HashSet<SessionId>>,
    /// Only worlds that had an edit since they were loaded.
    worlds: Mutex<HashMap<(u32, u32), Arc<WorldEdits>>>,
    /// What the worlds do.
    board: Arc<Board>,
    /// How many orders are not over.
    orders: AtomicUsize,
    stopping: AtomicBool,
}

impl Edits {
    /// Without orders it costs nothing. `folder` is for blocks that do not fit into memory; it
    /// belongs to the edits alone.
    pub fn new(config: Config, with_data: StateSet, folder: PathBuf) -> Self {
        let background = Background::new(config.workers);
        let memory = Arc::new(Memory::with_files(config.memory_bytes, Folder::new(folder)));
        // Only a crash leaves something there.
        if let Err(e) = memory.clear_files() {
            error!("the folder for blocks that wait cannot be emptied: {e}");
        }
        Self(Arc::new(Shared {
            background,
            memory,
            settings: config.settings,
            with_data,
            sessions: Mutex::default(),
            preparing: Mutex::default(),
            worlds: Mutex::default(),
            board: Arc::default(),
            orders: AtomicUsize::new(0),
            stopping: AtomicBool::new(false),
        }))
    }

    /// Takes an order from any thread. It starts after the earlier ones of its session.
    pub fn submit(&self, order: Order) {
        if self.0.stopping.load(Relaxed) {
            let mut listener = order.listener;
            return listener.finished(&nothing(End::Stopped));
        }
        self.0.orders.fetch_add(1, Relaxed);
        let start = lock(&self.0.sessions).enter(order.session, order);
        if let Some(order) = start {
            self.begin(order);
        }
    }

    /// The same in an event on the owner of the edit's world: a small edit that somebody waits for
    /// is read at once, and written in the next slice.
    pub fn submit_here(&self, order: Order, ctx: &Ctx<'_>) {
        let world = match &order.work {
            Work::Ready(start) => Some(key(start.world)),
            Work::Prepare(_) => None,
        };
        self.submit(order);
        let edits = world.and_then(|world| lock(&self.0.worlds).get(&world).cloned());
        if let Some(edits) = edits {
            edits.read_now(ctx, &self.0.with_data);
        }
    }

    /// Calls `step` in the background until it answers something, and `tell` with that. A step
    /// takes some milliseconds at most. Edits go first; a stop drops the work.
    pub fn work_through<T>(
        &self,
        mut step: impl FnMut() -> Option<T> + Send + 'static,
        tell: impl FnOnce(T) + Send + 'static,
    ) {
        let this = self.clone();
        self.0.background.run(false, move || {
            let start = Instant::now();
            while !this.0.stopping.load(Relaxed) {
                if let Some(answer) = step() {
                    return tell(answer);
                }
                if start.elapsed() >= SLICE {
                    return this.work_through(step, tell);
                }
            }
        });
    }

    /// Reserves the chunks of a world that no edit needs, neither a running nor a waiting one. An
    /// order whose edit is still to be prepared, such as a waiting undo, does not count: it finds
    /// the world as it is then. Only one reservation of a world at a time. Waits for the next tick of the
    /// world, so it needs a thread that nobody waits for. `None` if the server stops.
    pub fn reserve(&self, world: WorldHandle, mut chunks: Vec<ChunkPos>) -> Option<Reservation> {
        for order in lock(&self.0.sessions).all_waiting() {
            if let Work::Ready(start) = &order.work
                && key(start.world) == key(world)
            {
                retain_unused(&start.operation, &mut chunks);
            }
        }
        let world = self.world(world);
        let (sender, answer) = channel();
        self.tell(&world, Message::Reserve(chunks, sender));
        loop {
            match answer.recv_timeout(PATIENCE) {
                Ok(chunks) => {
                    let edits = self.clone();
                    return Some(Reservation {
                        edits,
                        world,
                        chunks,
                    });
                }
                Err(RecvTimeoutError::Timeout) if !self.0.stopping.load(Relaxed) => {}
                Err(_) => return None,
            }
        }
    }

    /// The number of background workers.
    pub fn workers(&self) -> usize {
        self.0.background.workers()
    }

    /// How many edits of a session wait behind the running one.
    pub fn waiting(&self, session: SessionId) -> usize {
        lock(&self.0.sessions).waiting(session)
    }

    /// What the edits of each world do that has some.
    pub fn activity(&self) -> Vec<WorldActivity> {
        self.0.board.read()
    }

    /// The running edit of a sender, and its world.
    pub fn edit_of(&self, whose: Sender) -> Option<(WorldHandle, Progress)> {
        self.0.board.edit_of(whose)
    }

    /// How many edits run or wait, in all sessions.
    pub fn count(&self) -> usize {
        self.0.orders.load(Relaxed)
    }

    /// What all edits hold together.
    pub fn memory(&self) -> &Memory {
        &self.0.memory
    }

    /// Ends the running edit of a session and drops its waiting ones. Answers how many it
    /// dropped, `None` if nothing was running.
    pub fn cancel(&self, session: SessionId) -> Option<usize> {
        if !lock(&self.0.sessions).is_running(session) {
            return None;
        }
        let dropped = self.drop_waiting(session, &End::Cancelled);
        lock(&self.0.preparing).remove(&session);
        for world in self.worlds() {
            self.tell(&world, Message::Cancel(session));
        }
        Some(dropped)
    }

    /// Ends the edits of a world that is about to be unloaded.
    pub fn leave_world(&self, world: WorldHandle) {
        let Some(world) = lock(&self.0.worlds).remove(&key(world)) else {
            return;
        };
        world.leave();
        world.tell(Message::End(lost_world()));
        // Its owner may never run again.
        self.schedule(&world, 0);
    }

    /// Ends all edits and waits a moment until their last results are kept.
    pub fn stop(&self) {
        self.0.stopping.store(true, Relaxed);
        let sessions = lock(&self.0.sessions).all();
        for session in sessions {
            self.drop_waiting(session, &End::Stopped);
        }
        let mut worlds = self.worlds();
        for world in &worlds {
            world.tell(Message::End(End::Stopped));
        }
        let start = Instant::now();
        loop {
            worlds.retain(|world| self.work(world, None));
            if worlds.is_empty() {
                return;
            }
            if start.elapsed() > STOP_WAIT {
                error!("some edits did not end in time; their history may lack its last entry");
                return;
            }
            if !self.0.background.help() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    fn drop_waiting(&self, session: SessionId, end: &End) -> usize {
        let dropped: Vec<_> = lock(&self.0.sessions).drop_waiting(session).collect();
        let count = dropped.len();
        self.0.orders.fetch_sub(count, Relaxed);
        for mut order in dropped {
            order.listener.finished(&nothing(end.clone()));
        }
        count
    }

    fn begin(&self, order: Order) {
        let Order {
            session,
            work,
            mut listener,
        } = order;
        let prepare = match work {
            Work::Ready(start) => return self.start(session, start, listener),
            Work::Prepare(prepare) => prepare,
        };
        lock(&self.0.preparing).insert(session);
        let this = self.clone();
        self.0.background.run(true, move || {
            // An undo that is prepared counts as begun, so nothing is prepared in vain.
            let is_wanted = lock(&this.0.preparing).contains(&session);
            let prepared = if is_wanted && !this.0.stopping.load(Relaxed) {
                prepare()
            } else {
                Ok(None)
            };
            let is_wanted = lock(&this.0.preparing).remove(&session);
            let end = match prepared {
                _ if this.0.stopping.load(Relaxed) => End::Stopped,
                Ok(Some(start)) if is_wanted => return this.start(session, start, listener),
                Ok(None) if is_wanted => End::Done,
                Ok(_) => End::Cancelled,
                Err(error) => End::Failed(Failure::Record(error)),
            };
            listener.finished(&nothing(end));
            this.start_next(session);
        });
    }

    fn start(&self, session: SessionId, start: Start, listener: Box<dyn Listener>) {
        let world = self.world(start.world);
        self.tell(&world, Message::Start(session, start, listener));
    }

    fn world(&self, world: WorldHandle) -> Arc<WorldEdits> {
        Arc::clone(lock(&self.0.worlds).entry(key(world)).or_insert_with(|| {
            WorldEdits::new(
                world,
                self.0.background.clone(),
                Arc::clone(&self.0.memory),
                self.0.settings,
                Arc::clone(&self.0.board),
            )
        }))
    }

    fn tell(&self, world: &Arc<WorldEdits>, message: Message) {
        if world.tell(message) {
            self.schedule(world, 0);
        }
    }

    /// Has the world's owner work on its edits after so many ticks.
    fn schedule(&self, world: &Arc<WorldEdits>, delay_ticks: u64) {
        let gone = world.is_gone();
        let owner = if gone {
            Owner::Global
        } else {
            Owner::World(world.world)
        };
        let (this, at) = (self.clone(), Arc::clone(world));
        let task = scheduler::run_on(owner, delay_ticks, move |ctx| {
            if at.is_gone() == gone && this.work(&at, (!gone).then_some(ctx)) {
                this.schedule(&at, 1);
            }
            Ok(())
        });
        if let Err(e) = task {
            error!("the edits of a world end, it takes no task: {e}");
            world.tell(Message::End(lost_world()));
            self.work(world, None);
        }
    }

    /// A slice of a world's edits. Answers whether another one has to follow.
    fn work(&self, world: &WorldEdits, ctx: Option<&Ctx<'_>>) -> bool {
        let slice = world.slice(ctx, &self.0.with_data, |session| self.waiting(session));
        for over in slice.over {
            self.close(over);
        }
        slice.again
    }

    fn close(&self, (session, mut listener, summary): Over) {
        listener.finished(&summary);
        self.start_next(session);
    }

    /// The running order of a session is over.
    fn start_next(&self, session: SessionId) {
        self.0.orders.fetch_sub(1, Relaxed);
        let next = lock(&self.0.sessions).next(session);
        if let Some(order) = next {
            self.begin(order);
        }
    }

    fn worlds(&self) -> Vec<Arc<WorldEdits>> {
        lock(&self.0.worlds).values().cloned().collect()
    }
}

/// The result of an edit that never started.
const fn nothing(end: End) -> Summary {
    Summary {
        end,
        changed: 0,
        entities: 0,
        left_out: 0,
        not_loaded: 0,
        took_ns: 0,
    }
}

const fn lost_world() -> End {
    End::Failed(Failure::World(WorldError::Unloaded))
}

const fn key(world: WorldHandle) -> (u32, u32) {
    (world.index, world.generation)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
