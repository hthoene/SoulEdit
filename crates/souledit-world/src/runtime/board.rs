//! What the edits do now and what that costs, for whoever wants to know.

use std::sync::{Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use souledit_core::engine::Progress;
use soulkit::command::Sender;
use soulkit_server::sdk::WorldHandle;

/// The ticks over which speed and time are measured.
const WINDOW: u32 = 20;

/// Where the worlds write what their edits do. A tick never waits for it.
#[derive(Debug, Default)]
pub struct Board(Mutex<Vec<WorldActivity>>);

/// What the edits of a world do.
#[derive(Clone, Debug)]
pub struct WorldActivity {
    /// The world.
    pub world: WorldHandle,
    /// Whose edits run, and how far they are.
    pub edits: Vec<(Sender, Progress)>,
    /// What they do in it together, and what that costs.
    pub rates: Rates,
}

/// How fast the edits of a world are and what they take, over the last second.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rates {
    /// Blocks changed per second.
    pub blocks: u64,
    /// The time on the world's thread per tick.
    pub tick: Duration,
}

/// Measures [`Rates`].
#[derive(Debug)]
pub struct Meter {
    /// When the window began, and the blocks changed until then.
    since: Instant,
    changed: u64,
    /// What it has seen since.
    spent: Duration,
    ticks: u32,
    /// Of the last full window; at first of what there is.
    rates: Rates,
    has_full: bool,
}

impl Board {
    /// Writes what a world does, or that it has no more edits. Answers `false` if somebody else is
    /// at the board; then nothing is written.
    pub fn write(
        &self,
        world: WorldHandle,
        edits: impl Iterator<Item = (Sender, Progress)>,
        rates: Option<Rates>,
    ) -> bool {
        let mut worlds = match self.0.try_lock() {
            Ok(worlds) => worlds,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => return false,
        };
        let at = worlds.iter().position(|entry| {
            (entry.world.index, entry.world.generation) == (world.index, world.generation)
        });
        match (at, rates) {
            (Some(at), Some(rates)) => {
                let entry = &mut worlds[at];
                entry.edits.clear();
                entry.edits.extend(edits);
                entry.rates = rates;
            }
            (None, Some(rates)) => worlds.push(WorldActivity {
                world,
                edits: edits.collect(),
                rates,
            }),
            (Some(at), None) => {
                worlds.swap_remove(at);
            }
            (None, None) => {}
        }
        true
    }

    /// The first edit of a sender, and the world it runs in.
    pub fn edit_of(&self, whose: Sender) -> Option<(WorldHandle, Progress)> {
        let worlds = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        worlds.iter().find_map(|at| {
            let mut edits = at.edits.iter();
            let (_, progress) = edits.find(|(sender, _)| *sender == whose)?;
            Some((at.world, *progress))
        })
    }

    /// What all worlds with edits do. Not for a tick.
    pub fn read(&self) -> Vec<WorldActivity> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Meter {
    /// Begins to measure an engine that has changed so many blocks.
    pub fn new(changed: u64) -> Self {
        Self {
            since: Instant::now(),
            changed,
            spent: Duration::ZERO,
            ticks: 0,
            rates: Rates::default(),
            has_full: false,
        }
    }

    /// A tick begins.
    pub fn begin(&mut self, now: Instant, changed: u64) {
        let is_full = self.ticks >= WINDOW;
        if is_full || self.ticks > 0 && !self.has_full {
            let took_ms = now.duration_since(self.since).as_millis().max(1);
            let blocks = u128::from(changed - self.changed) * 1_000 / took_ms;
            self.rates = Rates {
                blocks: u64::try_from(blocks).unwrap_or(u64::MAX),
                tick: self.spent / self.ticks,
            };
        }
        if is_full || self.ticks == 0 {
            *self = Self {
                since: now,
                rates: self.rates,
                has_full: self.has_full || is_full,
                ..Self::new(changed)
            };
        }
    }

    /// Time spent in a tick, outside of its slice.
    pub fn add(&mut self, spent: Duration) {
        self.spent += spent;
    }

    /// The slice of a tick is over.
    pub fn end(&mut self, spent: Duration) -> Rates {
        self.add(spent);
        self.ticks += 1;
        self.rates
    }
}
