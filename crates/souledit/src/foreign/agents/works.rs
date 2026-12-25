//! What agents have ordered, and how an end is told them.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, PoisonError};

use souledit_commands::foreign::{Ended, Plugin, Status};
use soulkit_api::tools::Progress;

/// How long the answer to an order is kept, longer than the order itself.
const KEPT_MS: u64 = 2 * 60 * 60 * 1_000;

/// What the agent is told once the order is over. It can be asked several times.
type Tells = Box<dyn Fn(&Ended) -> Progress + Send>;

/// The orders of agents by their ids.
#[derive(Default)]
pub struct Works(Mutex<HashMap<u128, Work>>);

struct Work {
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
    pub fn add(&self, id: u128, by: Plugin, since_ms: u64, tells: Tells) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, work| since_ms.saturating_sub(work.since_ms) < KEPT_MS);
        #[rustfmt::skip]
        all.insert(id, Work { by, since_ms, tells });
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
                Progress::at(share).doing(format!("{changed} blocks changed"))
            }
            Status::Ended(ended) => {
                let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
                (all.get(&id)?.tells)(ended)
            }
        })
    }
}
