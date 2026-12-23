//! Patterns while they are put together. Lists of blocks inside each other become one list, so
//! that a random mix costs one choice per block however it was written.

use super::choices::{Choices, Choose, Part, Random};
use super::{Pattern, Single};
use crate::common::section::MAX_CHOICES;
use crate::common::state::StateId;
use crate::parse::Context;

/// A pattern that can still be combined: a random choice, mostly between one thing.
#[derive(Debug)]
pub struct PatternPlan {
    /// States and their shares; [`StateId::KEEP`] stands for the block that is there.
    states: Vec<(StateId, f64)>,
    others: Vec<(Box<dyn Pattern>, f64)>,
    /// How many sections it asks for one section.
    looks: u64,
}

impl PatternPlan {
    /// One state.
    pub fn state(state: StateId) -> Self {
        Self::states([state])
    }

    /// One of several states, with equal shares.
    pub fn states(states: impl IntoIterator<Item = StateId>) -> Self {
        Self {
            states: states.into_iter().map(|state| (state, 1.0)).collect(),
            others: Vec::new(),
            looks: 1,
        }
    }

    /// Any other pattern.
    pub fn other(pattern: impl Pattern + 'static) -> Self {
        Self::looking(Box::new(pattern), 1)
    }

    /// A pattern that asks so many sections for one section.
    pub fn looking(pattern: Box<dyn Pattern>, looks: u64) -> Self {
        Self {
            states: Vec::new(),
            others: vec![(pattern, 1.0)],
            looks,
        }
    }

    /// How many sections it asks for one section.
    pub const fn looks(&self) -> u64 {
        self.looks
    }

    /// Whether the answer has nothing to do with the place that is asked for.
    pub fn is_same_everywhere(&self) -> bool {
        self.others.is_empty() && self.states.iter().all(|&(state, _)| state != StateId::KEEP)
    }

    /// A random choice between patterns with their shares, which are above 0.
    #[must_use]
    pub fn mix(parts: Vec<(Self, f64)>) -> Self {
        let mut mix = Self::states([]);
        mix.looks = 0;
        for (part, share) in parts {
            let own = part.states.iter().map(|&(_, s)| s);
            let whole: f64 = own.chain(part.others.iter().map(|&(_, s)| s)).sum();
            let scale = share / whole;
            mix.states
                .extend(part.states.iter().map(|&(state, s)| (state, s * scale)));
            mix.others
                .extend(part.others.into_iter().map(|(p, s)| (p, s * scale)));
            mix.looks = mix.looks.saturating_add(part.looks);
            if mix.states.len() > MAX_CHOICES {
                mix.merge();
            }
        }
        mix
    }

    /// Puts equal states together.
    fn merge(&mut self) {
        self.states.sort_by_key(|&(state, _)| state);
        self.states.dedup_by(|later, first| {
            let same = later.0 == first.0;
            if same {
                first.1 += later.1;
            }
            same
        });
    }

    /// The pattern as one of several choices.
    pub(super) fn into_part(mut self, context: &Context) -> Part {
        self.merge();
        match (&self.states[..], self.others.len()) {
            (&[(state, _)], 0) => return Part::State(state),
            ([], 1) => {
                if let Some((only, _)) = self.others.pop() {
                    return Part::Other(only);
                }
            }
            _ => {}
        }
        let states = self
            .states
            .into_iter()
            .map(|(s, share)| (Part::State(s), share));
        let others = self
            .others
            .into_iter()
            .map(|(p, share)| (Part::Other(p), share));
        let (parts, shares): (Vec<_>, Vec<_>) = states.chain(others).unzip();
        let (choices, places) = Choices::new(parts);
        let pick = Random::new(&shares, &places, context.random());
        Part::Other(Box::new(Choose { pick, choices }))
    }

    /// The blocks of a list one by one, in the order in which they are written, with their shares.
    /// Any other pattern is one choice.
    pub(super) fn into_parts(self, context: &Context) -> Vec<(Part, f64)> {
        if self.others.is_empty() && self.states.len() <= MAX_CHOICES {
            let whole: f64 = self.states.iter().map(|&(_, share)| share).sum();
            let states = self.states.into_iter();
            states
                .map(|(state, share)| (Part::State(state), share / whole))
                .collect()
        } else {
            vec![(self.into_part(context), 1.0)]
        }
    }

    /// The pattern, ready to use.
    pub fn into_pattern(self, context: &Context) -> Box<dyn Pattern> {
        match self.into_part(context) {
            Part::State(state) => Box::new(Single(state)),
            Part::Other(pattern) => pattern,
        }
    }
}
