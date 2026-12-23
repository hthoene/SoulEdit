//! Buffers that several workers take turns with.

use std::fmt::{self, Debug};
use std::sync::{Mutex, PoisonError};

/// Buffers between two calls of a pattern or mask: one for each worker that computes at the same time.
pub struct Buffers<T>(Mutex<Vec<T>>);

impl<T> Default for Buffers<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T> Buffers<T> {
    /// Lends a buffer, a new one from `make` if none is free. The lock is only held to fetch it
    /// and to bring it back.
    pub fn lend<R>(&self, make: impl FnOnce() -> T, use_it: impl FnOnce(&mut T) -> R) -> R {
        let free = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = free().pop();
        let mut buffer = kept.unwrap_or_else(make);
        let result = use_it(&mut buffer);
        free().push(buffer);
        result
    }
}

impl<T> Debug for Buffers<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Buffers")
    }
}
