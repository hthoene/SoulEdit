//! Deletes chosen chunks and brings them back. That waits for files and ticks: on native in a thread of
//! our own, the only place where the server allows it. The WASM build has none. There the same work
//! stops wherever it would wait, the server tells when to go on, and the plugin is free meanwhile.

use std::collections::HashSet;
use std::future::Future;
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use souledit_commands::deletion::{self, Ground, Place, Refusal, Restored, Stays};
use souledit_commands::session::Sender;
use souledit_commands::{NewDeletion, NewRestoring};
use souledit_core::common::pos::{BlockBox, BlockPos, ChunkPos};
use souledit_world::{Edits, Protection, Reservation, Teller, question};
use soulkit::message::{Message, Tone};
use soulkit_server::grants::Grant;
use soulkit_server::sdk::abi::trim::trim_keep;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::raw::trim;
use soulkit_server::sdk::trims::{self, TrimEnd, TrimTo};
use soulkit_server::sdk::{ChunkCapture, Error, ErrorCode, Owner, raw, scheduler, warn};
use soulkit_server::target::by_target;
use soulkit_server::{trouble, worlds};

use crate::facts;
use crate::plugin::CHUNKS;
use crate::server::{self, Server, Shared};

/// Whether work waits in a thread of its own.
const HAS_THREADS: bool = by_target(true, false);

/// How many chunks are read at once, at most those of a region. The WASM build does nothing else while
/// it reads.
const READ_AT_ONCE: usize = by_target(1024, 16);

/// Deletes chunks or brings them back, one after another.
#[derive(Debug, Default)]
pub struct Work {
    /// Whether the server can do it, known soon after the start.
    is_possible: OnceLock<bool>,
    job: Mutex<Option<Job>>,
    /// Ends a deletion before its next region.
    stop: AtomicBool,
}

/// What it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    /// Deletes chunks for somebody, who may cancel it.
    Delete(Sender),
    /// Something short.
    Other,
}

/// Lets the next one begin, even after a panic.
struct Turn(Arc<Shared>);

impl Drop for Turn {
    fn drop(&mut self) {
        *self.0.chunks.job() = None;
    }
}

impl Work {
    fn job(&self) -> MutexGuard<'_, Option<Job>> {
        self.job.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the server can delete chosen chunks; `None` while it starts.
    pub fn is_possible(&self) -> Option<bool> {
        self.is_possible.get().copied()
    }

    /// Ends the deletion of a sender. Answers whether there was one.
    pub fn cancel(&self, whose: Sender) -> bool {
        let is_theirs = *self.job() == Some(Job::Delete(whose));
        if is_theirs {
            self.stop();
        }
        is_theirs
    }

    /// Ends any deletion before its next region.
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }
}

/// Work that waits without a thread. Whoever wakes it has it go on in the background.
struct Task(Mutex<Option<Pin<Box<dyn Future<Output = ()> + Send>>>>);

impl Task {
    fn go_on(self: &Arc<Self>) {
        let mut work = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let waker = Waker::from(Arc::clone(self));
        let mut context = Context::from_waker(&waker);
        if let Some(now) = &mut *work
            && now.as_mut().poll(&mut context).is_ready()
        {
            *work = None;
        }
    }
}

impl Wake for Task {
    fn wake(self: Arc<Self>) {
        // It is refused only once the plugin stops, and then the work ends here.
        let _ = scheduler::run_async(move || self.go_on());
    }
}

/// Finds out what the server can do and tidies up what was deleted long ago.
pub fn start(shared: &Arc<Shared>) {
    let begins = begin(shared, Job::Other, |shared| async move {
        let is_possible = can_delete();
        shared.chunks.is_possible.get_or_init(|| is_possible);
        if is_possible {
            tidy(&shared);
        }
    });
    if begins == Some(false) {
        shared.chunks.is_possible.get_or_init(|| false);
    }
}

/// Whether the server lets us delete chunks.
fn can_delete() -> bool {
    // To delete nothing changes nothing; only a server that cannot delete refuses to.
    let world = worlds::by_number(0);
    let answer = if HAS_THREADS {
        trim::remove_chosen(world, "none", &[], &mut []).map(drop)
    } else if CHUNKS.iter().any(Grant::is_missing) {
        return false;
    } else {
        trims::remove_chosen(world, TrimTo::Run("none"), &[], |_, _| Ok(()))
    };
    !answer.is_err_and(|e| e.code() == ErrorCode::Unsupported)
}

/// Begins work. `None` if there is some already, `Some(false)` if it cannot begin.
fn begin<W: Future<Output = ()> + Send + 'static>(
    shared: &Arc<Shared>,
    job: Job,
    work: impl FnOnce(Arc<Shared>) -> W + Send + 'static,
) -> Option<bool> {
    let mut now = shared.chunks.job();
    if now.is_some() {
        return None;
    }
    *now = Some(job);
    shared.chunks.stop.store(false, Relaxed);
    drop(now);
    let turn = Turn(Arc::clone(shared));
    if !HAS_THREADS {
        let work = Box::pin(async move { work(Arc::clone(&turn.0)).await });
        let task = Arc::new(Task(Mutex::new(Some(work))));
        return Some(scheduler::run_async(move || task.go_on()).is_ok());
    }
    // It is not joined: at the end of the server it may wait for a tick that never comes, and
    // the server answers it that the world is gone.
    let thread = thread::Builder::new().name("souledit-chunks".to_owned());
    let work = move || {
        // The thread waits by itself, so this goes to the end at once.
        let done = pin!(work(Arc::clone(&turn.0))).poll(&mut Context::from_waker(Waker::noop()));
        debug_assert_eq!(done, Poll::Ready(()));
    };
    Some(thread.spawn(work).is_ok())
}

/// Deletes chunks and tells the sender what has become of them.
pub fn delete(server: &Server<impl server::Place>, mut order: NewDeletion) {
    let sender = server.sender;
    let begun = Message::new("chunk.delchunks.begun");
    run(
        server,
        Job::Delete(sender),
        Some(begun),
        |server| async move {
            let Some(field) = Field::of(&server, &order.world) else {
                return vec![world_gone(order.world)];
            };
            let shared = &server.shared;
            order.world = shared.state.worlds.key(&order.world);
            let settings = shared.state.settings();
            let is_cancelled = || shared.chunks.stop.load(Relaxed);
            let deleted = &shared.state.deleted;
            deletion::delete(&order, &field, deleted, &settings.chunks, is_cancelled).await
        },
    );
}

/// Brings deleted chunks back and tells the sender how many.
pub fn restore(server: &Server<impl server::Place>, mut order: NewRestoring) {
    run(server, Job::Other, None, |server| async move {
        let Some(field) = Field::of(&server, &order.world) else {
            return vec![world_gone(order.world)];
        };
        let state = &server.shared.state;
        order.world = state.worlds.key(&order.world);
        deletion::restore(&order, &field, &state.deleted).await
    });
}

fn run<W: Future<Output = Vec<Message>> + Send + 'static>(
    server: &Server<impl server::Place>,
    job: Job,
    begun: Option<Message>,
    work: impl FnOnce(Server) -> W + Send + 'static,
) {
    let there = server.anywhere();
    let begins = begin(&server.shared, job, |shared| async move {
        there.send(begun.into_iter().collect());
        let lines = work(there.anywhere()).await;
        there.send(lines);
        tidy(&shared);
    });
    let why = match begins {
        Some(true) => return,
        Some(false) => "chunk.delchunks.unsupported",
        None => "chunk.delchunks.busy",
    };
    server.send(vec![Message::new(why).tone(Tone::Error)]);
}

fn world_gone(world: String) -> Message {
    Message::new("common.edit.world-gone")
        .arg(world)
        .tone(Tone::Error)
}

/// Deletes for good what the settings no longer keep.
fn tidy(shared: &Shared) {
    let ground = |key: &str| {
        let world = shared.state.worlds.id(key);
        let world = world.as_deref().and_then(worlds::find)?;
        Field::new(shared, world, None)
    };
    let settings = shared.state.settings();
    if let Err(e) = deletion::tidy(&shared.state.deleted, &settings, now_ms(), ground) {
        trouble::note("removing deleted chunks", &"not removed");
        warn!("Deleted chunks that are kept too long cannot be removed: {e}");
    }
}

fn now_ms() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX))
}

/// A world whose chunks are deleted, for one sender.
struct Field {
    edits: Edits,
    world: World,
    /// The lowest and the highest block.
    heights: [i32; 2],
    protection: Option<Protection>,
}

impl Field {
    fn of(server: &Server, world: &str) -> Option<Self> {
        let world = worlds::find(world)?;
        Self::new(&server.shared, world, server.protection(world))
    }

    /// `None` if the world is gone.
    fn new(shared: &Shared, world: World, protection: Option<Protection>) -> Option<Self> {
        let heights = server::heights(world)?;
        Some(Self {
            edits: shared.running.get()?.edits.clone(),
            world,
            heights: [*heights.start(), *heights.end()],
            protection,
        })
    }

    /// The chunk around which the spawn is, if it is in this world.
    async fn spawn(&self) -> Result<Option<ChunkPos>, Refusal> {
        const MAIN: &str = "minecraft:overworld";
        let name = self.world.dimension().map_err(refusal)?;
        if name == "minecraft:the_end" {
            // The exit portal.
            return Ok(Some(ChunkPos::new(0, 0)));
        }
        if name != MAIN && raw::server::respawn_world().map_err(refusal)? != self.world.0 {
            return Ok(None);
        }
        // The main world tells the place also if it is in another one.
        let main = worlds::find(MAIN).ok_or(Refusal::Gone)?;
        let spawn = |ctx: &Ctx<'_>, world| Ok(ctx.world(world).spawn_point()?.pos);
        let at = worlds::block(ask(main, spawn).await?).section();
        Ok(Some(ChunkPos::new(at.x, at.z)))
    }

    /// The game time in ticks, and chunks as they are saved then.
    async fn capture(&self, chunks: &[ChunkPos]) -> Result<(i64, Vec<ChunkCapture>), Refusal> {
        let asked: Vec<_> = chunks.iter().map(|chunk| (chunk.x, chunk.z)).collect();
        if HAS_THREADS {
            let now = ask(self.world, raw::worlds::game_time);
            let now = now.await?;
            return Ok((now, self.world.capture_chunks(&asked).map_err(refusal)?));
        }
        let capture = move |ctx: &Ctx<'_>, world| {
            let there = ctx.world(world);
            let captures = asked.iter().map(|&(x, z)| there.capture_chunk(x, z));
            let captures = captures.collect::<Result<_>>()?;
            Ok((raw::worlds::game_time(ctx, world)?, captures))
        };
        ask(self.world, capture).await
    }

    /// Has the server do something with chunks and tell the end.
    async fn end_of(
        &self,
        begin: impl FnOnce(Teller<TrimEnd>) -> Result<()>,
    ) -> Result<TrimEnd, Refusal> {
        let (teller, answer) = question();
        begin(teller).map_err(refusal)?;
        let end = answer.get(|| false).await.ok_or(Refusal::Gone)?;
        if end.gone {
            return Err(Refusal::Gone);
        }
        match end.error {
            Some(error) => Err(refusal(error)),
            None => Ok(end),
        }
    }
}

/// Asks something in a tick of a world.
async fn ask<T: Send + 'static>(
    world: World,
    ask: impl FnOnce(&Ctx<'_>, WorldHandle) -> Result<T> + Send + 'static,
) -> Result<T, Refusal> {
    let (world, (teller, answer)) = (world.0, question());
    let ask = move |ctx: &Ctx<'_>| {
        // Whoever has asked waits for it.
        teller.tell(ask(ctx, world));
        Ok(())
    };
    scheduler::run_on(Owner::World(world), 0, ask).map_err(refusal)?;
    // A task that will never run is dropped, and the teller with it.
    let answer = answer.get(|| false).await.ok_or(Refusal::Gone)?;
    answer.map_err(refusal)
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "it stands in map_err, which gives the error away"
)]
fn refusal(error: Error) -> Refusal {
    match error.code() {
        ErrorCode::Unsupported => Refusal::Generator,
        ErrorCode::Disabled | ErrorCode::NotLoaded => Refusal::Gone,
        _ => Refusal::Failed(error.to_string()),
    }
}

/// As the server takes it: x in the low 32 bits, z in the high ones.
fn pack(chunk: ChunkPos) -> i64 {
    i64::from(chunk.x) & 0xFFFF_FFFF | i64::from(chunk.z) << 32
}

/// Hands on how it ended.
fn tells(teller: Teller<TrimEnd>) -> impl FnOnce(&Ctx<'_>, TrimEnd) -> Result<()> + Send {
    move |_, end| {
        // Whoever has asked may have given up.
        teller.tell(end);
        Ok(())
    }
}

fn stays(keep: u32) -> Option<Stays> {
    match keep {
        trim_keep::NONE => None,
        trim_keep::PLAYER => Some(Stays::Player),
        trim_keep::CHANGED => Some(Stays::Changed),
        trim_keep::MISSING => Some(Stays::Missing),
        trim_keep::UNREADABLE => Some(Stays::Unreadable),
        _ => Some(Stays::Loaded),
    }
}

impl Ground for Field {
    type Reserved = Reservation;

    fn now_ms(&self) -> u64 {
        now_ms()
    }

    fn free_mb(&self) -> Result<u64, Refusal> {
        let world = trim::world(self.world.0).map_err(refusal)?;
        Ok(world.free_bytes >> 20)
    }

    async fn places(&self, with_homes: bool) -> Result<Vec<Place>, Refusal> {
        if !HAS_THREADS {
            // The server names homes only to a thread.
            if with_homes {
                return Err(Refusal::Homes);
            }
            return Ok(self.spawn().await?.map(Place::Spawn).into_iter().collect());
        }
        let mut places = Vec::new();
        trim::places(self.world.0, 0, 0, &mut |area| {
            let at = ChunkPos::new(area.x, area.z);
            match area.keep {
                trim_keep::SPAWN => places.push(Place::Spawn(at)),
                trim_keep::PROTECTED if with_homes => places.push(Place::Home(at)),
                // The server looks for players itself, at the moment it deletes.
                _ => {}
            }
        })
        .map_err(refusal)?;
        Ok(places)
    }

    async fn unsaved_ms(&self, chunks: &[ChunkPos]) -> Result<Vec<Option<u64>>, Refusal> {
        const TICK_MS: u64 = 50;
        let mut all = Vec::with_capacity(chunks.len());
        for chunks in chunks.chunks(READ_AT_ONCE) {
            let (now, captures) = self.capture(chunks).await?;
            let age = |capture| match facts::long(capture, "LastUpdate") {
                // What does not tell when it was saved counts as new.
                Ok(saved) => {
                    let ticks = saved.map_or(0, |saved| now.saturating_sub(saved));
                    Ok(Some(
                        u64::try_from(ticks).unwrap_or(0).saturating_mul(TICK_MS),
                    ))
                }
                Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
                Err(e) => Err(refusal(e)),
            };
            for capture in captures {
                all.push(age(capture)?);
            }
        }
        Ok(all)
    }

    fn may_edit(&self, chunk: ChunkPos) -> bool {
        let Some(protection) = &self.protection else {
            return true;
        };
        let [low, high] = self.heights;
        let corner = |y, beside| BlockPos::new(chunk.x * 16 + beside, y, chunk.z * 16 + beside);
        protection.allows(&BlockBox::new(corner(low, 0), corner(high, 15)))
    }

    async fn reserve(&self, chunks: Vec<ChunkPos>) -> Option<(Reservation, Vec<ChunkPos>)> {
        let mut reserved = self.edits.reserve(self.world.0, chunks).await?;
        let chunks = std::mem::take(&mut reserved.chunks);
        Some((reserved, chunks))
    }

    fn create(&self) -> Result<String, Refusal> {
        trim::run_create(self.world.0).map_err(refusal)
    }

    async fn remove(&self, run: &str, chunks: &[ChunkPos]) -> Result<Vec<Option<Stays>>, Refusal> {
        if !HAS_THREADS {
            let chosen: Vec<_> = chunks.iter().map(|chunk| (chunk.x, chunk.z)).collect();
            let begin = |teller| {
                trims::remove_chosen(self.world.0, TrimTo::Run(run), &chosen, tells(teller))
            };
            let end = self.end_of(begin).await?;
            return Ok(end.results.into_iter().map(stays).collect());
        }
        let packed: Vec<_> = chunks.iter().copied().map(pack).collect();
        let mut results = vec![trim_keep::NONE; packed.len()];
        let removed = trim::remove_chosen(self.world.0, run, &packed, &mut results);
        if removed.map_err(refusal)?.gone != 0 {
            return Err(Refusal::Gone);
        }
        Ok(results.into_iter().map(stays).collect())
    }

    async fn leave_missing(
        &self,
        [x, z]: [i32; 2],
        chunks: &mut HashSet<ChunkPos>,
    ) -> Result<(), Refusal> {
        if !HAS_THREADS {
            // To scan the region keeps the plugin busy for as long as that takes.
            let asked: Vec<_> = chunks.iter().copied().collect();
            let ages = self.unsaved_ms(&asked).await?;
            let missing = asked.into_iter().zip(ages);
            *chunks = missing
                .filter_map(|(at, age)| age.is_none().then_some(at))
                .collect();
            return Ok(());
        }
        trim::scan_region(self.world.0, x, z, i64::MAX, &mut |chunk| {
            chunks.remove(&ChunkPos::new(chunk.x, chunk.z));
        })
        .map_err(refusal)
    }

    async fn restore(&self, run: &str) -> Result<Restored, Refusal> {
        if !HAS_THREADS {
            let begin = |teller| trims::restore(self.world.0, run, tells(teller));
            let end = self.end_of(begin).await?;
            return Ok(Restored {
                back: end.changed,
                present: end.present,
                is_damaged: end.damaged != 0,
            });
        }
        let world = self.world.0;
        let mut all = Restored::default();
        let files = trim::undo_files(world, run).map_err(refusal)?;
        // A file without chunks goes, and those behind it move up.
        for file in (0..files).rev() {
            let restored = trim::restore(world, run, file).map_err(refusal)?;
            if restored.gone != 0 {
                return Err(Refusal::Gone);
            }
            all.back += restored.restored;
            all.present += restored.present;
            all.is_damaged |= restored.damaged != 0;
        }
        Ok(all)
    }

    fn bytes(&self, run: &str) -> Result<u64, Refusal> {
        let run = trim::run_info(self.world.0, run).map_err(refusal)?;
        Ok(run.bytes)
    }

    fn discard(&self, run: &str) -> Result<(), Refusal> {
        let world = self.world.0;
        match trim::run_remove(world, run) {
            // Somebody has deleted its folder.
            Err(e) if e.code() == ErrorCode::NotFound && trim::world(world).is_ok() => Ok(()),
            done => done.map_err(refusal),
        }
    }
}
