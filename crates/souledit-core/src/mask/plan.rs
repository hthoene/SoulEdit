//! Masks while they are put together. What only looks at states is merged into one set of states,
//! so a section is asked for it once and by its palette.

use std::sync::Arc;

use super::moved::Moved;
use super::named::Inside;
use super::neighbors::Neighbors;
use super::{Mask, States};
use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::common::shape::Shape;
use crate::common::shared::Failure;
use crate::common::state::{Direction, StateSet, StateTable};
use crate::op::Reach;
use crate::world::{Later, OldWorld};

/// A mask that can still be combined.
#[derive(Debug)]
pub struct MaskPlan {
    form: Form,
    /// How many sections it asks for one section.
    looks: u64,
}

#[derive(Debug)]
enum Form {
    States(StateSet),
    Other(Box<dyn Mask>),
}

impl MaskPlan {
    /// The blocks with one of these states.
    pub const fn states(states: StateSet) -> Self {
        Self {
            form: Form::States(states),
            looks: 1,
        }
    }

    /// Any other mask.
    pub fn other(mask: impl Mask + 'static) -> Self {
        Self::looking(Box::new(mask), 1)
    }

    /// The blocks inside a shape.
    pub fn inside(shape: Arc<dyn Shape>) -> Self {
        Self::other(Inside(shape))
    }

    fn looking(mask: Box<dyn Mask>, looks: u64) -> Self {
        Self {
            form: Form::Other(mask),
            looks,
        }
    }

    /// No block.
    pub const fn nothing() -> Self {
        Self::states(StateSet::new())
    }

    /// Every block.
    pub fn everything(table: &StateTable) -> Self {
        Self::states(table.all_but(&StateSet::new()))
    }

    /// How many sections it asks for one section.
    pub const fn looks(&self) -> u64 {
        self.looks
    }

    /// What it reads besides the section itself.
    pub fn reach(&self) -> Reach {
        match &self.form {
            Form::States(_) => Reach::NONE,
            Form::Other(mask) => mask.reach(),
        }
    }

    /// The mask, ready to use.
    pub fn into_mask(self, table: &StateTable) -> Box<dyn Mask> {
        match self.form {
            Form::States(states) => Box::new(States::new(states, table)),
            Form::Other(mask) => mask,
        }
    }

    /// The blocks that do not match.
    #[must_use]
    pub fn not(self, table: &StateTable) -> Self {
        match self.form {
            Form::States(states) => Self::states(table.all_but(&states)),
            Form::Other(mask) => Self::looking(Box::new(Not(mask)), self.looks),
        }
    }

    /// The blocks that match all of the parts.
    #[must_use]
    pub fn all(parts: Vec<Self>, table: &StateTable) -> Self {
        Self::join(parts, table, StateSet::intersect, |masks| {
            Box::new(All(masks))
        })
    }

    /// The blocks that match at least one of the parts.
    #[must_use]
    pub fn any(parts: Vec<Self>, table: &StateTable) -> Self {
        Self::join(parts, table, StateSet::unite, |masks| Box::new(Any(masks)))
    }

    fn join(
        parts: Vec<Self>,
        table: &StateTable,
        merge: fn(&mut StateSet, &StateSet),
        combine: Combine,
    ) -> Self {
        let looks = parts
            .iter()
            .fold(0, |sum: u64, p| sum.saturating_add(p.looks));
        let mut merged: Option<StateSet> = None;
        let mut masks = Vec::new();
        for part in parts {
            match (part.form, &mut merged) {
                (Form::Other(mask), _) => masks.push(mask),
                (Form::States(states), Some(merged)) => merge(merged, &states),
                (Form::States(states), None) => merged = Some(states),
            }
        }
        if masks.is_empty() {
            return Self::states(merged.unwrap_or_default());
        }
        // What looks no further than the block is cheap and leaves less for the others.
        masks.sort_by_key(|mask| {
            let reach = mask.reach();
            (reach.foreign, reach.blocks)
        });
        if let Some(states) = merged {
            masks.insert(0, Box::new(States::new(states, table)));
        }
        match masks.pop() {
            Some(only) if masks.is_empty() => Self::looking(only, looks),
            last => {
                masks.extend(last);
                Self::looking(combine(masks), looks)
            }
        }
    }

    /// The blocks of which `count` of the neighbours on `sides` match.
    #[must_use]
    pub fn neighbors(
        self,
        sides: &'static [Direction],
        count: std::ops::RangeInclusive<u8>,
        table: &StateTable,
    ) -> Self {
        let looks = self.looks.saturating_mul(sides.len() as u64 + 1);
        let mask = self.into_mask(table);
        Self::looking(Box::new(Neighbors::new(mask, sides, count)), looks)
    }

    /// The blocks for which the one `offset` away matches.
    #[must_use]
    pub fn moved(self, offset: [i32; 3], table: &StateTable) -> Self {
        let looks = self.looks.saturating_mul(8);
        let mask = self.into_mask(table);
        Self::looking(Box::new(Moved::new(mask, offset)), looks)
    }
}

/// Makes one mask of several.
type Combine = fn(Vec<Box<dyn Mask>>) -> Box<dyn Mask>;

fn reach_of(masks: &[Box<dyn Mask>]) -> Reach {
    let reaches = masks.iter().map(|mask| mask.reach());
    reaches.fold(Reach::NONE, Reach::and)
}

#[derive(Debug)]
struct Not(Box<dyn Mask>);

impl Mask for Not {
    fn reach(&self) -> Reach {
        self.0.reach()
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        let mut matching = set.clone();
        self.0.retain(at, old, &mut matching);
        if old.later().is_some_and(Later::is_asked) {
            // Nobody knows yet what does not match.
            matching = BlockSet::FULL;
        }
        set.subtract(&matching);
    }

    fn failure(&self) -> Option<&Failure> {
        self.0.failure()
    }
}

#[derive(Debug)]
struct All(Vec<Box<dyn Mask>>);

impl Mask for All {
    fn reach(&self) -> Reach {
        reach_of(&self.0)
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        for mask in &self.0 {
            if set.is_empty() {
                return;
            }
            mask.retain(at, old, set);
        }
    }

    fn failure(&self) -> Option<&Failure> {
        self.0.iter().find_map(|mask| mask.failure())
    }
}

#[derive(Debug)]
struct Any(Vec<Box<dyn Mask>>);

impl Mask for Any {
    fn reach(&self) -> Reach {
        reach_of(&self.0)
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        let mut missing = set.clone();
        for mask in &self.0 {
            if missing.is_empty() {
                return;
            }
            let mut found = missing.clone();
            mask.retain(at, old, &mut found);
            missing.subtract(&found);
        }
        set.subtract(&missing);
    }

    fn failure(&self) -> Option<&Failure> {
        self.0.iter().find_map(|mask| mask.failure())
    }
}
