//! What all parts of one edit share while it is computed.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

pub use soulkit::message::{Message, Text};

use super::memory::Memory;

/// What the patterns, masks and expressions of one edit have in common.
#[derive(Debug, Default)]
pub struct Shared {
    memory: Mutex<Memory>,
    failure: OnceLock<Failure>,
    has_formulas: AtomicBool,
    edit: OnceLock<u64>,
}

/// Why computing an edit could not go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// A formula in a mask or pattern.
    Formula(Mistake),
    /// The part of the clipboard that lies on disk could not be read; the reason.
    Clipboard(String),
    /// The builds of a pattern could not be read or are too large; what a player is told.
    Builds(Box<Message>),
    /// Old content could not be read from the history or a backup; the reason.
    Backup(String),
    /// A pattern or mask of another plugin.
    Foreign(Fault),
}

/// Why a pattern or mask of another plugin could not go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// The id of the plugin.
    pub plugin: String,
    /// What it did.
    pub what: Wrong,
}

/// What another plugin did wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// It answers an error, with this text.
    Said(String),
    /// Its answer makes no sense; the reason, for its author.
    Nonsense(String),
    /// It could not be called for too long.
    Busy,
    /// It is no longer there.
    Gone,
}

impl Fault {
    /// What a player is told.
    pub fn text(&self) -> Text {
        let (key, more) = match &self.what {
            Wrong::Said(text) => ("pattern-mask.foreign.said", Some(text)),
            Wrong::Nonsense(why) => ("pattern-mask.foreign.nonsense", Some(why)),
            Wrong::Busy => ("pattern-mask.foreign.busy", None),
            Wrong::Gone => ("pattern-mask.foreign.gone", None),
        };
        let args = [Some(&self.plugin), more];
        Text {
            key,
            args: args.into_iter().flatten().cloned().collect(),
        }
    }
}

/// What is wrong in a formula.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mistake {
    /// What was typed.
    pub text: String,
    /// The faulty bytes of it.
    pub at: Range<usize>,
    /// What is wrong there.
    pub what: Text,
}

impl Shared {
    /// The first failure. From then on nothing of the edit matches or changes anything, so whoever
    /// runs the edit looks here before writing and ends it.
    pub fn failure(&self) -> Option<&Failure> {
        self.failure.get()
    }

    /// Whether something of the edit is a formula, so that one block may take long.
    pub(crate) fn has_formulas(&self) -> bool {
        self.has_formulas.load(Relaxed)
    }

    pub(crate) fn has_a_formula(&self) {
        self.has_formulas.store(true, Relaxed);
    }

    /// Notes a failure. The first one is the one that is shown.
    pub(crate) fn fail(&self, failure: Failure) {
        let _ = self.failure.set(failure);
    }

    /// A number that no other edit has.
    pub(crate) fn edit(&self) -> u64 {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        *self.edit.get_or_init(|| NEXT.fetch_add(1, Relaxed))
    }

    /// The numbers that last as long as the edit.
    pub(crate) fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
