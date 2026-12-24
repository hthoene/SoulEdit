//! Patterns, masks and brushes of other plugins. Whoever can call these plugins implements [`Ask`];
//! here is the rest: their names, what they are asked and what a wrong answer does.
//!
//! Patterns and masks are asked section by section, by several workers at once and in any order. Nothing they
//! answer reaches the world before it is checked.

mod ask;
mod later;
mod names;
mod pace;
mod read;
#[cfg(test)]
pub(crate) mod tests;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::common::pos::{BlockPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shared::{Failure, Shared};
use crate::common::state::{StateId, StateSet, StateTable};
use crate::mask::Mask;
use crate::op::Reach;
use crate::parse::Context;
use crate::pattern::Pattern;
use crate::world::OldWorld;
use later::{Kept, Question};

pub use crate::common::shared::{Fault, Wrong};
pub use ask::{Ask, Filled, KEEP, NoAnswer, Request};
pub use later::Later;
pub use names::{Entry, MAX_NAME, MAX_OFFERS, Names, Offer, Offers, Refused};
pub use pace::Pace;
pub(crate) use read::{Plan, read};

/// What a plugin adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// What an edit puts somewhere.
    Pattern,
    /// Which blocks it may change.
    Mask,
    /// What a click does. Whoever has the clicks asks for it; only the names are kept here.
    Brush,
}

/// What an edit knows of other plugins.
#[derive(Clone, Debug)]
pub struct Others {
    /// What they have added.
    pub names: Arc<Names>,
    /// The id of the world of the edit, `minecraft:overworld`.
    pub world: Arc<str>,
}

/// A pattern or mask of another plugin with its arguments, at one place in a text.
#[derive(Debug)]
pub(crate) struct Asked {
    /// Tells it from all others.
    number: u64,
    entry: Arc<Entry>,
    arguments: Vec<String>,
    world: Arc<str>,
    seed: u64,
    shared: Arc<Shared>,
}

impl Asked {
    fn new(entry: Arc<Entry>, arguments: Vec<String>, world: Arc<str>, context: &Context) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            number: NEXT.fetch_add(1, Relaxed),
            entry,
            arguments,
            world,
            seed: context.random().at(BlockPos::new(0, 0, 0)),
            shared: Arc::clone(&context.shared),
        }
    }

    fn fail(&self, what: Wrong) {
        self.shared.fail(self.failure(what));
    }

    fn failure(&self, what: Wrong) -> Failure {
        Failure::Foreign(self.entry.fault(what))
    }

    /// Asks about a section. `None` if there is no answer: then the edit has failed, or the work on
    /// the section is thrown away and done again later.
    fn ask<T>(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        set: &BlockSet,
        kept: fn(&Later) -> &Kept<T>,
        call: impl Fn(&dyn Ask, &Request<'_>) -> Result<T, NoAnswer>,
    ) -> Option<Arc<T>> {
        let later = old.later();
        if self.shared.failure().is_some() || later.is_some_and(Later::is_asked) {
            return None;
        }
        let question = later.map(|later| {
            let (by, wanted) = (self.number, set.clone());
            (kept(later), Question { by, at, wanted })
        });
        let known = question.as_ref();
        if let Some(answer) = known.and_then(|(kept, question)| kept.get(question)) {
            return Some(answer);
        }
        let content = old.section(at)?;
        let Some(ask) = self.entry.ask() else {
            self.fail(Wrong::Gone);
            return None;
        };
        let request = Request {
            name: self.entry.name(),
            arguments: &self.arguments,
            edit: self.shared.edit(),
            seed: self.seed,
            world: &self.world,
            section: at,
            old: &content.blocks,
            wanted: set,
        };
        let mut times = 0;
        loop {
            match call(ask, &request) {
                Ok(answer) => {
                    let answer = Arc::new(answer);
                    if let Some((kept, question)) = question {
                        kept.keep(question, &answer);
                    }
                    return Some(answer);
                }
                Err(NoAnswer::Busy) => {
                    if let Some(later) = later {
                        later.ask(self.failure(Wrong::Busy));
                        return None;
                    }
                    if !ask.wait(times) {
                        self.fail(Wrong::Busy);
                        return None;
                    }
                    times += 1;
                }
                Err(NoAnswer::Said(text)) => {
                    self.fail(Wrong::Said(text));
                    return None;
                }
                Err(NoAnswer::Gone) => {
                    self.fail(Wrong::Gone);
                    return None;
                }
            }
        }
    }
}

const REACH: Reach = Reach {
    foreign: true,
    ..Reach::NONE
};

#[derive(Debug)]
struct ForeignPattern {
    asked: Asked,
    states: Arc<StateTable>,
    /// What it may not place. Such a block stays as it is.
    forbidden: StateSet,
}

impl Pattern for ForeignPattern {
    fn reach(&self) -> Reach {
        REACH
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        if set.is_empty() {
            return;
        }
        let answer = self.asked.ask(
            at,
            old,
            set,
            |later| &later.filled,
            |ask, request| ask.fill(request),
        );
        let Some(answer) = answer else {
            return;
        };
        match answer.section(&self.states) {
            Ok(section) => new.blocks.fill_from(
                set,
                &section,
                |block| block,
                |state| {
                    let is_put = state != StateId::KEEP && !self.forbidden.contains(state);
                    is_put.then_some(state)
                },
            ),
            Err(nonsense) => self.asked.fail(Wrong::Nonsense(nonsense)),
        }
    }
}

#[derive(Debug)]
struct ForeignMask(Asked);

impl Mask for ForeignMask {
    fn reach(&self) -> Reach {
        REACH
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        if set.is_empty() {
            return;
        }
        let answer = self.0.ask(
            at,
            old,
            set,
            |later| &later.matching,
            |ask, request| ask.matching(request),
        );
        let found = answer.and_then(|answer| {
            let found = BlockSet::from_bytes(&answer);
            if found.is_none() {
                let nonsense = format!("{} bytes instead of 512", answer.len());
                self.0.fail(Wrong::Nonsense(nonsense));
            }
            found
        });
        match found {
            Some(found) => set.intersect(&found),
            None => *set = BlockSet::EMPTY,
        }
    }

    fn failure(&self) -> Option<&Failure> {
        self.0.shared.failure()
    }
}
