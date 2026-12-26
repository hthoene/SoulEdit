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
    End, Failure, Memory, Progress, Rehearsal, SessionId, Sessions, Settings, Summary,
    retain_unused,
};
use souledit_core::world::WorldError;
use soulkit::command::Sender;
use soulkit_server::sdk::{Ctx, Owner, WorldHandle, error, scheduler};
use soulkit_server::target::by_target;
use soulkit_server::{Background, trouble};

use super::board::Board;
use super::world::{Message, Over, WorldEdits};
use super::{Handle, Listener, Order, Start, Work, WorldActivity};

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
    sessions: Mutex<Sessions<Queued>>,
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

/// An order, and the handle if somebody may cancel it alone.
type Queued = (Order, Option<Handle>);

impl Edits {
    /// Without orders it costs nothing. `folder` is for blocks that do not fit into memory; it
    /// belongs to the edits alone.
    pub fn new(config: Config, with_data: StateSet, folder: PathBuf) -> Self {
        let background = Background::new(config.workers);
        let memory = Arc::new(Memory::with_files(config.memory_bytes, Folder::new(folder)));
        // Only a crash leaves something there.
        if let Err(e) = memory.clear_files() {
            trouble::note("emptying the folder for blocks that wait", &e);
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
        self.enter(order, None);
    }

    /// The same for an order that can be cancelled alone with this handle. If that has happened
    /// already, its listener hears so at once.
    pub fn submit_as(&self, order: Order, handle: &Handle) {
        self.enter(order, Some(handle.clone()));
    }

    fn enter(&self, mut order: Order, handle: Option<Handle>) {
        if self.0.stopping.load(Relaxed) {
            return order.listener.finished(&nothing(End::Stopped));
        }
        let start = {
            let mut sessions = lock(&self.0.sessions);
            // Asked with the lock held: whoever cancels it later finds it among those that wait.
            if handle.as_ref().is_some_and(Handle::is_cancelled) {
                drop(sessions);
                return order.listener.finished(&nothing(End::Cancelled));
            }
            self.0.orders.fetch_add(1, Relaxed);
            sessions.enter(order.session, (order, handle))
        };
        if let Some(queued) = start {
            self.begin(queued);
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

    /// Finds out what an edit would change after all that are ordered in its world, without changing
    /// anything. It is no order: nobody waits for it, it loads no chunks, and it leaves entities out. An
    /// earlier rehearsal of the session is called off.
    pub fn rehearse(&self, session: SessionId, work: Work, rehearsal: Rehearsal) {
        if self.0.stopping.load(Relaxed) {
            return;
        }
        let this = self.clone();
        let begin = move |start: Start| {
            let world = this.world(start.world);
            this.tell(&world, Message::Rehearse(session, start, rehearsal));
        };
        match work {
            Work::Ready(start) => begin(*start),
            Work::Prepare(prepare) => self.0.background.run(true, move || {
                if let Ok(Some(start)) = prepare() {
                    begin(start);
                }
            }),
        }
    }

    /// Calls the rehearsal of a session in a world off.
    pub fn stop_rehearsing(&self, session: SessionId, world: WorldHandle) {
        let known = lock(&self.0.worlds).get(&key(world)).cloned();
        if let Some(world) = known {
            self.tell(&world, Message::StopRehearsing(session));
        }
    }

    /// How many edits of a world are over: another number after each.
    pub fn over_in(&self, world: WorldHandle) -> u64 {
        let known = lock(&self.0.worlds).get(&key(world)).cloned();
        known.map_or(0, |world| world.over())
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
        for (order, _) in lock(&self.0.sessions).all_waiting() {
            if let Work::Ready(start) = &order.work
                && key(start.world) == key(world)
            {
                retain_unused(&start.operation, start.updates.is_some(), &mut chunks);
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

    /// Cancels one order of a session, whether it runs, waits or has not even been handed in; all
    /// others go on. What it has written stays, and its history with it, as with
    /// [`cancel`](Self::cancel). Its listener hears of the end. Nothing happens if it is over.
    pub fn cancel_one(&self, session: SessionId, handle: &Handle) {
        // Wherever the order is on its way to the engine, it is asked for this there.
        handle.cancel();
        let is_it = |(_, other): &Queued| other.as_ref().is_some_and(|other| other.is(handle));
        let waiting = lock(&self.0.sessions).take_waiting(session, is_it);
        if let Some((mut order, _)) = waiting {
            self.0.orders.fetch_sub(1, Relaxed);
            return order.listener.finished(&nothing(End::Cancelled));
        }
        for world in self.worlds() {
            self.tell(&world, Message::CancelOne(handle.clone()));
        }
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
                // What still waits learns that it is over, such as a file that is half written.
                while self.0.background.work_here() {}
                return;
            }
            if start.elapsed() > STOP_WAIT {
                trouble::note("stopping the edits", &"too slow");
                error!("some edits did not end in time; their history may lack its last entry");
                return;
            }
            // The server starts no more tasks of a plugin that is being switched off.
            if !self.0.background.work_here() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    fn drop_waiting(&self, session: SessionId, end: &End) -> usize {
        let dropped: Vec<_> = lock(&self.0.sessions).drop_waiting(session).collect();
        let count = dropped.len();
        self.0.orders.fetch_sub(count, Relaxed);
        for (mut order, _) in dropped {
            order.listener.finished(&nothing(end.clone()));
        }
        count
    }

    fn begin(&self, (order, handle): Queued) {
        let Order {
            session,
            work,
            mut listener,
        } = order;
        let prepare = match work {
            Work::Ready(start) => return self.start(session, *start, listener, handle),
            Work::Prepare(prepare) => prepare,
        };
        lock(&self.0.preparing).insert(session);
        let this = self.clone();
        self.0.background.run(true, move || {
            // An undo that is prepared counts as begun, so nothing is prepared in vain.
            let is_cancelled = || handle.as_ref().is_some_and(Handle::is_cancelled);
            let is_wanted = lock(&this.0.preparing).contains(&session) && !is_cancelled();
            let prepared = if is_wanted && !this.0.stopping.load(Relaxed) {
                prepare()
            } else {
                Ok(None)
            };
            let is_wanted = lock(&this.0.preparing).remove(&session) && !is_cancelled();
            let end = match prepared {
                _ if this.0.stopping.load(Relaxed) => End::Stopped,
                Ok(Some(start)) if is_wanted => {
                    return this.start(session, start, listener, handle);
                }
                Ok(None) if is_wanted => End::Done,
                Ok(_) => End::Cancelled,
                Err(error) => End::Failed(Failure::Record(error)),
            };
            listener.finished(&nothing(end));
            this.start_next(session);
        });
    }

    fn start(
        &self,
        session: SessionId,
        start: Start,
        listener: Box<dyn Listener>,
        handle: Option<Handle>,
    ) {
        let world = self.world(start.world);
        self.tell(&world, Message::Start(session, start, listener, handle));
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
            trouble::note("working on a world", &e);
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
        if let Some(queued) = next {
            self.begin(queued);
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
        updated: 0,
        unpaid: Vec::new(),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes down which order has ended, and how.
    #[derive(Debug)]
    struct Note(u32, Arc<Mutex<Vec<(u32, End)>>>);

    impl Listener for Note {
        fn progress(&mut self, _: &Progress, _: usize) {}

        fn finished(&mut self, summary: &Summary) {
            lock(&self.1).push((self.0, summary.end.clone()));
        }
    }

    /// Without a server no job runs, so the first order of a session never gets beyond its
    /// preparation, and the others wait.
    #[test]
    fn one_waiting_order_is_cancelled_and_the_others_stay() {
        let config = Config {
            workers: 1,
            memory_bytes: 1 << 20,
            settings: Settings::default(),
        };
        let folder = std::env::temp_dir().join("souledit-world-cancel-one");
        let edits = Edits::new(config, StateSet::new(), folder);
        let ends = Arc::default();
        let order = |number| Order {
            session: SessionId(7),
            work: Work::Prepare(Box::new(|| Ok(None))),
            listener: Box::new(Note(number, Arc::clone(&ends))),
        };
        let handles = [(); 4].map(|()| Handle::new());
        edits.submit(order(0));
        for (number, handle) in (1..).zip(&handles[..3]) {
            edits.submit_as(order(number), handle);
        }
        let session = SessionId(7);
        // Another session has no such order.
        edits.cancel_one(SessionId(8), &Handle::new());
        edits.cancel_one(session, &handles[1]);
        edits.cancel_one(session, &handles[1]);
        assert_eq!(*lock(&ends), [(2, End::Cancelled)]);
        assert_eq!((edits.waiting(session), edits.count()), (2, 3));

        // Before it is handed in.
        edits.cancel_one(session, &handles[3]);
        edits.submit_as(order(4), &handles[3]);
        assert_eq!(lock(&ends)[1..], [(4, End::Cancelled)]);
        assert_eq!((edits.waiting(session), edits.count()), (2, 3));

        // All of the session, as before.
        assert_eq!(edits.cancel(session), Some(2));
        let dropped = [(1, End::Cancelled), (3, End::Cancelled)];
        assert_eq!(lock(&ends)[2..], dropped);
    }
}
