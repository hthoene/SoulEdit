//! A bound for memory: that of all running edits together, and that of all clipboards.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use crate::common::pos::SECTION_BLOCKS;
use crate::common::storage::{Files, Storage, StoredFile};

/// What a section takes in its working form, apart from its palette.
pub(super) const SECTION_BYTES: usize = SECTION_BLOCKS * size_of::<u16>();

/// Bytes that edits may hold at the same time, shared by the engines of all worlds, or those that
/// clipboards may. Nothing is reserved until it is needed.
#[derive(Debug)]
pub struct Memory {
    limit: usize,
    used: AtomicUsize,
    /// How many of them are old sections that nobody works with.
    waiting: AtomicUsize,
    /// Where such sections go that would take too much.
    files: Option<Box<dyn Files>>,
    next_file: AtomicU64,
}

/// Bytes taken from [`Memory`], given back when dropped.
#[derive(Debug)]
pub(crate) struct Permit {
    memory: Arc<Memory>,
    bytes: usize,
    waits: bool,
}

impl Memory {
    /// A bound of `limit` bytes. Edits that need the old world as a whole exceed it.
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            used: AtomicUsize::new(0),
            waiting: AtomicUsize::new(0),
            files: None,
            next_file: AtomicU64::new(0),
        }
    }

    /// The bound in bytes.
    pub const fn limit(&self) -> usize {
        self.limit
    }

    /// The same with a folder for what does not fit. It has to be empty or
    /// [cleared](Self::clear_files), and nobody else may use it.
    pub fn with_files(limit: usize, folder: impl Storage) -> Self {
        Self {
            files: Some(Box::new(folder)),
            ..Self::new(limit)
        }
    }

    /// Deletes what is left of an earlier run. Touches files; call it before the first edit.
    pub fn clear_files(&self) -> io::Result<()> {
        self.files.as_ref().map_or(Ok(()), |files| files.clear())
    }

    /// The bytes held now.
    pub fn used(&self) -> usize {
        self.used.load(Relaxed)
    }

    pub(crate) fn has(&self, bytes: usize) -> bool {
        self.used().saturating_add(bytes) <= self.limit
    }

    /// Whether these bytes are too many to let them lie in their working form.
    pub(super) const fn is_much(&self, bytes: u64) -> bool {
        bytes > (self.limit / 4) as u64
    }

    /// Takes bytes even above the bound: an edit that holds nothing must be able to go on. Others
    /// ask with [`has`](Self::has) before, so two worlds at once exceed it by a chunk at most.
    pub(crate) fn take(self: &Arc<Self>, bytes: usize) -> Permit {
        self.used.fetch_add(bytes, Relaxed);
        Permit {
            memory: Arc::clone(self),
            bytes,
            waits: false,
        }
    }

    /// Takes bytes for sections that wait, `None` if they should go into a file. A quarter always
    /// remains for those that somebody works with, so the edits can go on.
    pub(super) fn take_to_wait(self: &Arc<Self>, bytes: usize) -> Option<Permit> {
        let before = self.waiting.fetch_add(bytes, Relaxed);
        if self.files.is_some() && before + bytes > self.limit / 4 * 3 {
            self.waiting.fetch_sub(bytes, Relaxed);
            return None;
        }
        let mut permit = self.take(bytes);
        permit.waits = true;
        Some(permit)
    }

    /// Makes a file and answers its name.
    pub(super) fn create_file(&self) -> io::Result<(String, Box<dyn StoredFile>)> {
        let name = format!("{}.tmp", self.next_file.fetch_add(1, Relaxed));
        let files = self.files.as_ref().ok_or(io::ErrorKind::Unsupported)?;
        let file = files.create(&name)?;
        Ok((name, file))
    }

    /// Deletes a file. One that stays is deleted with the next start.
    pub(super) fn remove_file(&self, name: &str) {
        if let Some(files) = &self.files {
            let _ = files.remove(name);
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

    /// The same, but if the memory is full, above its bound, unless these bytes alone are more than
    /// all of it: for the little that cannot lie on disk.
    pub(crate) fn insist(&mut self, bytes: usize, spare: usize) -> bool {
        let is_possible = self.bytes.saturating_add(bytes) <= self.memory.limit;
        self.grow(bytes, spare)
            || is_possible && {
                self.add(bytes);
                true
            }
    }

    /// Takes more bytes even above the bound.
    pub(crate) fn add(&mut self, bytes: usize) {
        self.memory.used.fetch_add(bytes, Relaxed);
        self.bytes += bytes;
    }

    /// Gives some of them back.
    pub(crate) fn shrink(&mut self, bytes: usize) {
        let bytes = bytes.min(self.bytes);
        self.memory.used.fetch_sub(bytes, Relaxed);
        self.bytes -= bytes;
    }

    pub(crate) const fn bytes(&self) -> usize {
        self.bytes
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.memory.used.fetch_sub(self.bytes, Relaxed);
        if self.waits {
            self.memory.waiting.fetch_sub(self.bytes, Relaxed);
        }
    }
}
