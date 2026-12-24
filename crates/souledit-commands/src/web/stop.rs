//! Ends work from outside, also while it waits for somebody else.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard, PoisonError};

type End = Box<dyn FnOnce() + Send>;

/// Says that work is to end.
#[derive(Default)]
pub struct Stop {
    is_stopped: AtomicBool,
    /// Wakes the work up while it waits.
    end: Mutex<Option<End>>,
}

impl Stop {
    fn end(&self) -> MutexGuard<'_, Option<End>> {
        self.end.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends the work.
    pub fn stop(&self) {
        self.is_stopped.store(true, SeqCst);
        let end = self.end().take();
        if let Some(end) = end {
            end();
        }
    }

    /// Whether the work is to end.
    pub fn is_stopped(&self) -> bool {
        self.is_stopped.load(SeqCst)
    }

    /// What wakes the work up from now on, instead of what did before. Runs at once if the work is to
    /// end already.
    pub fn wake_with(&self, end: impl FnOnce() + Send + 'static) {
        let mut own = self.end();
        // Looked at behind the lock: whoever stops the work later finds `end`.
        if self.is_stopped() {
            drop(own);
            end();
        } else {
            *own = Some(Box::new(end));
        }
    }
}

impl fmt::Debug for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Stop").field(&self.is_stopped()).finish()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicU32;

    use super::*;

    #[test]
    fn whoever_waits_is_woken_once_before_and_after() {
        let woken = Arc::new(AtomicU32::new(0));
        let wake = || {
            let woken = Arc::clone(&woken);
            move || {
                woken.fetch_add(1, SeqCst);
            }
        };
        let stop = Stop::default();
        stop.wake_with(wake());
        assert!(!stop.is_stopped());
        stop.stop();
        stop.stop();
        assert_eq!((stop.is_stopped(), woken.load(SeqCst)), (true, 1));
        stop.wake_with(wake());
        assert_eq!(woken.load(SeqCst), 2);
    }
}
