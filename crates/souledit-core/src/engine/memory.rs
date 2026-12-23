//! A bound for memory: that of all running edits together, and that of all clipboards.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Bytes that edits may hold at the same time, shared by the engines of all worlds, or those that
/// clipboards may. Nothing is reserved until it is needed.
#[derive(Debug)]
pub struct Memory {
    limit: usize,
    used: AtomicUsize,
}

/// Bytes taken from [`Memory`], given back when dropped.
#[derive(Debug)]
pub(crate) struct Permit {
    memory: Arc<Memory>,
    bytes: usize,
}

impl Memory {
    /// A bound of `limit` bytes.
    pub const fn new(limit: usize) -> Self {
        Self {
            limit,
            used: AtomicUsize::new(0),
        }
    }

    /// The bound in bytes.
    pub const fn limit(&self) -> usize {
        self.limit
    }

    /// The bytes held now.
    pub fn used(&self) -> usize {
        self.used.load(Relaxed)
    }

    pub(crate) fn has(&self, bytes: usize) -> bool {
        self.used().saturating_add(bytes) <= self.limit
    }

    /// Takes bytes even above the bound: an edit that holds nothing must be able to go on. Others
    /// ask with [`has`](Self::has) before, so two worlds at once exceed it by a chunk at most.
    pub(crate) fn take(self: &Arc<Self>, bytes: usize) -> Permit {
        self.used.fetch_add(bytes, Relaxed);
        Permit {
            memory: Arc::clone(self),
            bytes,
        }
    }
}

impl Permit {
    /// Takes more bytes, if the memory has them besides `spare` others that are about to be free.
    pub(crate) fn grow(&mut self, bytes: usize, spare: usize) -> bool {
        let limit = self.memory.limit.saturating_add(spare);
        let is_free = self.memory.used().saturating_add(bytes) <= limit;
        if is_free {
            self.memory.used.fetch_add(bytes, Relaxed);
            self.bytes += bytes;
        }
        is_free
    }

    pub(crate) const fn bytes(&self) -> usize {
        self.bytes
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.memory.used.fetch_sub(self.bytes, Relaxed);
    }
}
