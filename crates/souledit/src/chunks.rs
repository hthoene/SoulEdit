//! Deletes chosen chunks and brings them back. The server takes that only from a thread of our
//! own, because it waits for files and ticks.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use souledit_commands::deletion::{self, Ground, Place, Refusal, Restored, Stays};
use souledit_commands::session::Sender;
use souledit_commands::{NewDeletion, NewRestoring};
use souledit_core::common::pos::{BlockBox, BlockPos, ChunkPos};
use souledit_world::{Edits, Protection, Reservation};
use soulkit::message::{Message, Tone};
use soulkit_server::sdk::abi::trim::trim_keep;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::raw::trim;
use soulkit_server::sdk::{Error, ErrorCode, Owner, raw, scheduler, warn};
use soulkit_server::{trouble, worlds};

use crate::facts;
use crate::server::{self, Server, Shared};

/// The one thread that deletes chunks or brings them back, while there is something to do.
#[derive(Debug, Default)]
pub struct Work {
    /// Whether the server can do it, known soon after the start.
    is_possible: OnceLock<bool>,
    job: Mutex<Option<Job>>,
    /// Ends a deletion before its next region.
    stop: AtomicBool,
}

/// What the thread does.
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

/// Finds out what the server can do and tidies up what was deleted long ago.
pub fn start(shared: &Arc<Shared>) {
    let work = |shared: &Arc<Shared>| {
        // To delete nothing changes nothing; only a server that cannot delete refuses to.
        let answer = trim::remove_chosen(worlds::by_number(0), "none", &[], &mut []);
        let is_possible = !answer.is_err_and(|e| e.code() == ErrorCode::Unsupported);
        shared.chunks.is_possible.get_or_init(|| is_possible);
        if is_possible {
            tidy(shared);
        }
    };
    if !begin(shared, Job::Other, work).unwrap_or(true) {
        // There are no threads in the sandbox.
        shared.chunks.is_possible.get_or_init(|| false);
    }
}

/// Runs work on the thread. `None` if it is busy, `Some(false)` if there cannot be one.
fn begin(
    shared: &Arc<Shared>,
    job: Job,
    work: impl FnOnce(&Arc<Shared>) + Send + 'static,
) -> Option<bool> {
    let mut now = shared.chunks.job();
    if now.is_some() {
        return None;
    }
    *now = Some(job);
    shared.chunks.stop.store(false, Relaxed);
    drop(now);
    let turn = Turn(Arc::clone(shared));
    // It is not joined: at the end of the server it may wait for a tick that never comes, and
    // the server answers it that the world is gone.
    let thread = thread::Builder::new().name("souledit-chunks".to_owned());
    Some(thread.spawn(move || work(&turn.0)).is_ok())
}

/// Deletes chunks and tells the sender what has become of them.
pub fn delete(server: &Server<impl server::Place>, mut order: NewDeletion) {
    let sender = server.sender;
    let begun = Message::new("chunk.delchunks.begun");
    run(server, Job::Delete(sender), Some(begun), move |server| {
        let Some(field) = Field::of(server, &order.world) else {
            return vec![world_gone(order.world)];
        };
        let shared = &server.shared;
        order.world = shared.state.worlds.key(&order.world);
        let settings = shared.state.settings();
        let is_cancelled = || shared.chunks.stop.load(Relaxed);
        let deleted = &shared.state.deleted;
        deletion::delete(&order, &field, deleted, &settings.chunks, is_cancelled)
    });
}

/// Brings deleted chunks back and tells the sender how many.
pub fn restore(server: &Server<impl server::Place>, mut order: NewRestoring) {
    run(server, Job::Other, None, move |server| {
        let Some(field) = Field::of(server, &order.world) else {
            return vec![world_gone(order.world)];
        };
        let state = &server.shared.state;
        order.world = state.worlds.key(&order.world);
        deletion::restore(&order, &field, &state.deleted)
    });
}

fn run(
    server: &Server<impl server::Place>,
    job: Job,
    begun: Option<Message>,
    work: impl FnOnce(&Server) -> Vec<Message> + Send + 'static,
) {
    let there = server.anywhere();
    let begins = begin(&server.shared, job, move |shared| {
        there.send(begun.into_iter().collect());
        let lines = work(&there);
        there.send(lines);
        tidy(shared);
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

    /// The game time of the world, in ticks.
    fn game_time(&self) -> Result<i64, Refusal> {
        let (world, (sender, answer)) = (self.world.0, mpsc::channel());
        let ask = move |ctx: &Ctx<'_>| {
            // Whoever has asked waits for it.
            let _ = sender.send(raw::worlds::game_time(ctx, world));
            Ok(())
        };
        scheduler::run_on(Owner::World(world), 0, ask).map_err(refusal)?;
        // A task that will never run is dropped, and the channel with it.
        let time = answer.recv().map_err(|_| Refusal::Gone)?;
        time.map_err(refusal)
    }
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

    fn places(&self) -> Result<Vec<Place>, Refusal> {
        let mut places = Vec::new();
        trim::places(self.world.0, 0, 0, &mut |area| {
            let at = ChunkPos::new(area.x, area.z);
            match area.keep {
                trim_keep::SPAWN => places.push(Place::Spawn(at)),
                trim_keep::PROTECTED => places.push(Place::Home(at)),
                // The server looks for players itself, at the moment it deletes.
                _ => {}
            }
        })
        .map_err(refusal)?;
        Ok(places)
    }

    fn unsaved_ms(&self, chunks: &[ChunkPos]) -> Result<Vec<Option<u64>>, Refusal> {
        const TICK_MS: u64 = 50;
        let now = self.game_time()?;
        let asked: Vec<_> = chunks.iter().map(|chunk| (chunk.x, chunk.z)).collect();
        let captures = self.world.capture_chunks(&asked).map_err(refusal)?;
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
        captures.into_iter().map(age).collect()
    }

    fn may_edit(&self, chunk: ChunkPos) -> bool {
        let Some(protection) = &self.protection else {
            return true;
        };
        let [low, high] = self.heights;
        let corner = |y, beside| BlockPos::new(chunk.x * 16 + beside, y, chunk.z * 16 + beside);
        protection.allows(&BlockBox::new(corner(low, 0), corner(high, 15)))
    }

    fn reserve(&self, chunks: Vec<ChunkPos>) -> Option<(Reservation, Vec<ChunkPos>)> {
        let mut reserved = self.edits.reserve(self.world.0, chunks)?;
        let chunks = std::mem::take(&mut reserved.chunks);
        Some((reserved, chunks))
    }

    fn create(&self) -> Result<String, Refusal> {
        trim::run_create(self.world.0).map_err(refusal)
    }

    fn remove(&self, run: &str, chunks: &[ChunkPos]) -> Result<Vec<Option<Stays>>, Refusal> {
        let packed: Vec<_> = chunks.iter().copied().map(pack).collect();
        let mut results = vec![trim_keep::NONE; packed.len()];
        let removed = trim::remove_chosen(self.world.0, run, &packed, &mut results);
        if removed.map_err(refusal)?.gone != 0 {
            return Err(Refusal::Gone);
        }
        Ok(results.into_iter().map(stays).collect())
    }

    fn stored(&self, [x, z]: [i32; 2]) -> Result<Vec<ChunkPos>, Refusal> {
        let mut chunks = Vec::new();
        trim::scan_region(self.world.0, x, z, i64::MAX, &mut |chunk| {
            chunks.push(ChunkPos::new(chunk.x, chunk.z));
        })
        .map_err(refusal)?;
        Ok(chunks)
    }

    fn restore(&self, run: &str) -> Result<Restored, Refusal> {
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
