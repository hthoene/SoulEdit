//! Work that goes on later because another plugin is busy.

use std::cell::RefCell;
use std::sync::Arc;

use super::Filled;
use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::common::shared::Failure;

/// Puts off a piece of work that cannot go on now. What came of it is thrown away, and later it is
/// done again from the beginning. What other plugins have answered for it until then is kept, so
/// that it gets a little further each time.
#[derive(Debug, Default)]
pub struct Later {
    why: RefCell<Option<Failure>>,
    pub(super) filled: Kept<Filled>,
    pub(super) matching: Kept<Vec<u8>>,
}

/// Answers to the questions of one piece of work.
#[derive(Debug)]
pub(super) struct Kept<T>(RefCell<Vec<(Question, Arc<T>)>>);

/// Who asks about which blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Question {
    /// The number of the pattern or mask.
    pub by: u64,
    pub at: SectionPos,
    pub wanted: BlockSet,
}

impl Later {
    /// Puts the work off. `failure` ends the edit if that takes too long.
    pub(super) fn ask(&self, failure: Failure) {
        self.why.replace(Some(failure));
    }

    /// Whether the work is put off, so that nothing it still computes counts.
    pub fn is_asked(&self) -> bool {
        self.why.borrow().is_some()
    }

    /// How many answers the piece of work has got so far.
    pub(crate) fn answers(&self) -> usize {
        self.filled.0.borrow().len() + self.matching.0.borrow().len()
    }

    /// At the end of a piece of work: why it has to be done again, or `None` if it is through.
    pub(crate) fn take(&self) -> Option<Failure> {
        let why = self.why.take();
        if why.is_none() {
            self.filled.0.borrow_mut().clear();
            self.matching.0.borrow_mut().clear();
        }
        why
    }
}

impl<T> Kept<T> {
    pub fn get(&self, question: &Question) -> Option<Arc<T>> {
        let kept = self.0.borrow();
        let known = kept.iter().find(|(known, _)| known == question);
        known.map(|(_, answer)| Arc::clone(answer))
    }

    pub fn keep(&self, question: Question, answer: &Arc<T>) {
        self.0.borrow_mut().push((question, Arc::clone(answer)));
    }
}

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}
