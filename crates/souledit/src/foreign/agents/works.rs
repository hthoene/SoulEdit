//! What agents have ordered, and how an end is told them.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, PoisonError};

use souledit_commands::foreign::{Ended, Plugin, Status};

use soulkit_api::tools::Progress;

use super::owners::Keeping;

/// How long the answer to an order is kept, longer than the order itself.
const KEPT_MS: u64 = 2 * 60 * 60 * 1_000;

/// What the agent is told once the order is over. It can be asked several times.
type Tells = Box<dyn Fn(&Ended) -> Progress + Send>;

/// Looks again whose places are there, every so often as long as the order is not over.
const AGAIN_MS: u64 = 2_000;

/// The orders of agents by their ids.
#[derive(Default)]
pub struct Works(Mutex<HashMap<u128, Work>>);

/// For whom an order is and what it keeps out of.
#[derive(Default)]
pub struct Whom {
    /// The player.
    pub player: Option<u128>,
    /// The places.
    pub keeping: Option<Keeping>,
}

struct Work {
    /// The player for whom it is.
    player: Option<u128>,
    /// What it keeps out of, and when it was last looked at.
    keeping: Option<(Keeping, u64)>,
    /// In whose name it runs.
    by: Plugin,
    since_ms: u64,
    tells: Tells,
}

impl fmt::Debug for Works {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Works")
    }
}

impl Works {
    /// Notes an order before it is given.
    pub fn add(&self, id: u128, by: Plugin, since_ms: u64, (whom, tells): (Whom, Tells)) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, work| since_ms.saturating_sub(work.since_ms) < KEPT_MS);
        let work = Work {
            player: whom.player,
            keeping: whom.keeping.map(|keeping| (keeping, since_ms)),
            by,
            since_ms,
            tells,
        };
        all.insert(id, work);
    }

    /// Forgets one that was not taken.
    pub fn remove(&self, id: u128) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(&id);
    }

    /// In whose name an order runs.
    pub fn by(&self, id: u128) -> Option<Plugin> {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.get(&id).map(|work| work.by.clone())
    }

    /// The orders for a player, over or not.
    pub fn of_player(&self, player: u128) -> Vec<(Plugin, u128)> {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let of_player = all.iter().filter(|(_, work)| work.player == Some(player));
        of_player.map(|(id, work)| (work.by.clone(), *id)).collect()
    }

    /// What an open order keeps out of, if it is time to look again whose places there are.
    pub fn to_refresh(&self, id: u128, status: &Status, now_ms: u64) -> Option<Keeping> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let work = all.get_mut(&id)?;
        if matches!(status, Status::Ended(_)) {
            return None;
        }
        let (keeping, last_ms) = work.keeping.as_mut()?;
        let is_due = now_ms.saturating_sub(*last_ms) >= AGAIN_MS;
        is_due.then(|| {
            *last_ms = now_ms;
            keeping.clone()
        })
    }

    /// How far an order is.
    pub fn progress(&self, id: u128, status: &Status) -> Option<Progress> {
        Some(match status {
            Status::Waiting => Progress::at(Some(0.0)).doing("waits for earlier work"),
            Status::Running {
                changed,
                done,
                chunks,
            } => {
                #[expect(clippy::cast_precision_loss, reason = "a share need not be exact")]
                let share = (*chunks > 0).then(|| *done as f64 / *chunks as f64);
                let progress = Progress::at(share).doing(format!("{changed} blocks changed"));
                progress.changed(*changed)
            }
            Status::Ended(ended) => {
                let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
                // A preview and a copy have changed nothing.
                (all.get(&id)?.tells)(ended).changed(ended.changed)
            }
        })
    }
}
