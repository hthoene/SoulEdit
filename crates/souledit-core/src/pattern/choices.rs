//! Patterns that pick one of several others for each block.

use std::fmt::Debug;

use super::Pattern;
use crate::common::pos::{SECTION_BLOCKS, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::StateId;
use crate::op::Reach;
use crate::world::OldWorld;

/// One of several choices.
#[derive(Debug)]
pub enum Part {
    /// One state; [`StateId::KEEP`] stands for the block that is there.
    State(StateId),
    /// Any other pattern.
    Other(Box<dyn Pattern>),
}

/// What can be picked. Plain states come first, so that a pick mostly is a place in the palette.
#[derive(Debug)]
pub struct Choices {
    states: Vec<StateId>,
    others: Vec<Box<dyn Pattern>>,
}

/// The place of each block's choice.
pub type Picks = [u16; SECTION_BLOCKS];

/// Which choice each block gets.
pub trait Pick: Debug + Send + Sync {
    /// Writes the place of the choice for each block of `set`; it may write others too.
    fn pick(&self, at: SectionPos, set: &BlockSet, picks: &mut Picks);
}

/// Choices and the rule that picks between them.
#[derive(Debug)]
pub struct Choose<P> {
    /// The rule.
    pub pick: P,
    /// The choices.
    pub choices: Choices,
}

impl Choices {
    /// Puts the parts in order and answers for each one the place by which it is picked. Equal
    /// states get the same place.
    pub fn new(parts: Vec<Part>) -> (Self, Vec<u16>) {
        let mut states: Vec<_> = parts
            .iter()
            .filter_map(|part| match part {
                Part::State(state) if *state != StateId::KEEP => Some(*state),
                _ => None,
            })
            .collect();
        states.sort_unstable();
        states.dedup();
        let mut others = Vec::new();
        // A place behind all choices picks nothing.
        let place = |at: usize| u16::try_from(at).unwrap_or(u16::MAX);
        let places = parts
            .into_iter()
            .map(|part| match part {
                Part::State(state) => states.binary_search(&state).map_or(u16::MAX, place),
                Part::Other(other) => {
                    others.push(other);
                    place(states.len() + others.len() - 1)
                }
            })
            .collect();
        (Self { states, others }, places)
    }
}

impl<P: Pick> Pattern for Choose<P> {
    fn reach(&self) -> Reach {
        let reaches = self.choices.others.iter().map(|other| other.reach());
        reaches.fold(Reach::NONE, Reach::and)
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        if set.is_empty() {
            return;
        }
        let Choices { states, others } = &self.choices;
        let mut picks = [0; SECTION_BLOCKS];
        self.pick.pick(at, set, &mut picks);
        new.blocks.fill_picked(set, states, &picks);
        for (number, other) in others.iter().enumerate() {
            let place = states.len() + number;
            let mut part = BlockSet::from_indices(&picks, |pick| usize::from(pick) == place);
            part.intersect(set);
            if !part.is_empty() {
                other.fill(at, old, &part, new);
            }
        }
    }
}

/// Picks at random, each choice with its share. For any number of choices one look into a table
/// is enough (Walker's alias method): a random number selects an entry, and what is left of it
/// one of the entry's two choices.
#[derive(Debug)]
pub struct Random {
    entries: Vec<Entry>,
    random: PositionRandom,
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    /// Below this the second choice is taken.
    limit: u32,
    choices: [u16; 2],
}

impl Random {
    /// The rule for shares above 0 and the places of their choices, equally many.
    pub fn new(shares: &[f64], places: &[u16], random: PositionRandom) -> Self {
        let average = shares.iter().sum::<f64>() / count(shares.len());
        let mut left: Vec<f64> = shares.iter().map(|share| share / average).collect();
        let entry = |&place| Entry {
            limit: u32::MAX,
            choices: [place; 2],
        };
        let mut entries: Vec<_> = places.iter().map(entry).collect();
        // Each choice below the average fills up its entry with one above it.
        let (mut below, mut above): (Vec<_>, Vec<_>) =
            (0..entries.len()).partition(|&at| left[at] < 1.0);
        while let (Some(&large), Some(small)) = (above.last(), below.pop()) {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a share of the whole range"
            )]
            let limit = (left[small] * f64::from(u32::MAX)) as u32;
            entries[small].limit = limit;
            entries[small].choices[0] = places[large];
            left[large] -= 1.0 - left[small];
            if left[large] < 1.0 {
                above.pop();
                below.push(large);
            }
        }
        Self { entries, random }
    }
}

#[allow(clippy::cast_precision_loss, reason = "far below 2^52")]
const fn count(n: usize) -> f64 {
    n as f64
}

impl Pick for Random {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the lower half is what is left"
    )]
    fn pick(&self, at: SectionPos, set: &BlockSet, picks: &mut Picks) {
        let entries = &self.entries[..];
        self.random.for_rows(at, set, |row, random| {
            for (pick, &random) in picks[row..row + 16].iter_mut().zip(random) {
                let product = u64::from(random) * entries.len() as u64;
                let entry = &entries[(product >> 32) as usize];
                // Not a branch: it would be wrong every other time.
                *pick = entry.choices[usize::from((product as u32) < entry.limit)];
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_picked_with_their_shares() {
        let shares = [70.0, 5.0, 24.5, 0.5];
        let pick = Random::new(&shares, &[7, 8, 9, 7], PositionRandom::new(3));
        let mut found = [0_u32; 3];
        for y in 0..50 {
            let mut picks = [0; SECTION_BLOCKS];
            pick.pick(SectionPos::new(0, y, 0), &BlockSet::FULL, &mut picks);
            for pick in picks {
                found[usize::from(pick) - 7] += 1;
            }
        }
        for (found, share) in found.into_iter().zip([70.5, 5.0, 24.5]) {
            let percent = f64::from(found) / f64::from(50 * 4096) * 100.0;
            assert!(
                (percent - share).abs() < 0.5,
                "{percent} instead of {share}"
            );
        }
    }
}
