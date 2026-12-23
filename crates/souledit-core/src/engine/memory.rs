//! The bound for the memory of all running edits together.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Bytes that edits may hold at the same time, shared by the engines of all worlds. Nothing is
/// reserved until an edit needs it.
#[derive(Debug)]
pub struct Memory {
    limit: usize,
    used: AtomicUsize,
}

/// Bytes taken from [`Memory`], given back when dropped.
#[derive(Debug)]
pub(super) struct Permit {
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

    /// The bytes held now.
    pub fn used(&self) -> usize {
        self.used.load(Relaxed)
    }

    pub(super) fn has(&self, bytes: usize) -> bool {
        self.used().saturating_add(bytes) <= self.limit
    }

    /// Takes bytes even above the bound: an edit that holds nothing must be able to go on. Others
    /// ask with [`has`](Self::has) before, so two worlds at once exceed it by a chunk at most.
    pub(super) fn take(self: &Arc<Self>, bytes: usize) -> Permit {
        self.used.fetch_add(bytes, Relaxed);
        Permit {
            memory: Arc::clone(self),
            bytes,
        }
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.memory.used.fetch_sub(self.bytes, Relaxed);
    }
}
