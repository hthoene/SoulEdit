//! How fast another plugin answers.

use std::sync::{Mutex, PoisonError};

/// Over so many answers the time is averaged.
const ANSWERS: u32 = 64;
/// An answer that takes longer than this on average is slow.
const SLOW_NS: u64 = 5_000_000;

/// Notices when a plugin answers slowly, once. Whoever calls it keeps one for each plugin.
#[derive(Debug, Default)]
pub struct Pace(Mutex<Timed>);

#[derive(Debug, Default)]
struct Timed {
    answers: u32,
    sum_ns: u64,
    is_told: bool,
}

impl Pace {
    /// Counts an answer that took so long. With the last of 64 slow ones it gives the average, to
    /// be told in the log; after that never again.
    pub fn took(&self, ns: u64) -> Option<u64> {
        let mut timed = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if timed.is_told {
            return None;
        }
        timed.answers += 1;
        timed.sum_ns = timed.sum_ns.saturating_add(ns);
        if timed.answers < ANSWERS {
            return None;
        }
        let average = timed.sum_ns / u64::from(ANSWERS);
        let is_slow = average > SLOW_NS;
        *timed = Timed {
            is_told: is_slow,
            ..Timed::default()
        };
        is_slow.then_some(average)
    }
}
