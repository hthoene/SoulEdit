//! What all parts of one edit share while it is computed.

use std::ops::Range;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use super::memory::Memory;

/// What the patterns, masks and expressions of one edit have in common.
#[derive(Debug, Default)]
pub struct Shared {
    memory: Mutex<Memory>,
    failure: OnceLock<Failure>,
}

/// Why computing an edit could not go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// What was typed.
    pub text: String,
    /// The faulty bytes of it.
    pub at: Range<usize>,
    /// What is wrong there.
    pub what: Text,
}

/// A text of the language files with what stands for its `%s`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    /// The key without the plugin's name.
    pub key: &'static str,
    /// What the `%s` stand for: names, numbers and typed text.
    pub args: Vec<String>,
}

impl Shared {
    /// The first failure. From then on nothing of the edit matches or changes anything, so whoever
    /// runs the edit looks here before writing and ends it.
    pub fn failure(&self) -> Option<&Failure> {
        self.failure.get()
    }

    /// Notes a failure. The first one is the one that is shown.
    pub(crate) fn fail(&self, failure: Failure) {
        let _ = self.failure.set(failure);
    }

    /// The numbers that last as long as the edit.
    pub(crate) fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
