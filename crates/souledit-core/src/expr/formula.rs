//! Expressions for the blocks of whole sections.

use std::fmt::Debug;
use std::ops::Range;
use std::sync::Arc;

use super::{ExprError, Expression, Frame, Memory, Place, Space, Surroundings, Variables, length};
use crate::common::buffers::Buffers;
use crate::common::pos::{BlockIndex, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::BlockSet;
use crate::common::shared::{Failure, Mistake, Shared};
use crate::common::state::OldNumbers;
use crate::op::Reach;
use crate::parse::{Context, ParseError, ParseErrorKind, Reader};
use crate::world::OldWorld;

/// An expression together with everything it needs to run for the blocks of an edit.
#[derive(Debug)]
pub struct Formula {
    text: String,
    expression: Expression,
    space: Space,
    reach: Reach,
    /// What the variables behind `x`, `y` and `z` start with.
    more: Vec<f64>,
    random: PositionRandom,
    /// Whether `x`, `y` and `z` are 0 instead of what the space says.
    hidden: [bool; 3],
    numbers: Option<Arc<OldNumbers>>,
    shared: Arc<Shared>,
    frames: Buffers<Frame>,
}

impl Formula {
    /// Reads an expression over `x`, `y` and `z` in the coordinates of `space`, and more variables
    /// with the values they start with.
    pub fn parse(
        text: &str,
        space: Space,
        more: &[(&str, f64)],
        context: &Context,
    ) -> Result<Self, ExprError> {
        let mut names = vec!["x", "y", "z"];
        names.extend(more.iter().map(|(name, _)| *name));
        let variables = Variables {
            names: &names,
            world: true,
        };
        let expression = Expression::parse(text, variables)?;
        let reach = expression.reach(&space);
        context.shared.has_a_formula();
        Ok(Self {
            text: text.to_owned(),
            space,
            more: more.iter().map(|(_, value)| *value).collect(),
            random: context.random(),
            hidden: context.coordinates().hidden,
            numbers: expression.looks_around().then(|| context.old_numbers()),
            shared: Arc::clone(&context.shared),
            frames: Buffers::default(),
            expression,
            reach,
        })
    }

    /// Reads the expression that comes next in a mask or pattern.
    pub(crate) fn read(reader: &mut Reader<'_>, more: &[(&str, f64)]) -> Result<Self, ParseError> {
        let start = reader.at();
        let text = &reader.rest()[..length(reader.rest())];
        let space = Space::around(reader.context().coordinates().zero());
        let formula = Self::parse(text, space, more, reader.context());
        reader.skip(text.len());
        formula.map_err(|error| ParseError {
            at: start + error.at.start..start + error.at.end,
            kind: ParseErrorKind::Expression(error.kind),
        })
    }

    /// The expression.
    pub const fn expression(&self) -> &Expression {
        &self.expression
    }

    /// Whether the text names a variable. It may then have another value after a run.
    pub fn names(&self, variable: &str) -> bool {
        let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
        self.text
            .split(|c| !is_part(c))
            .any(|word| word == variable)
    }

    /// The coordinates it calculates with.
    pub const fn space(&self) -> &Space {
        &self.space
    }

    /// What went wrong with an expression of the edit.
    pub fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    /// What it reads besides the section itself.
    pub const fn reach(&self) -> Reach {
        self.reach
    }

    /// Takes the blocks out of `set` for which the value is not above 0.
    pub fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        let mut matching = BlockSet::EMPTY;
        let done = if self.expression.is_pure() && !self.expression.reads(0) {
            // All blocks of a row have the same value.
            let mut firsts = BlockSet::EMPTY;
            for (row, _) in set.rows(at) {
                if let Some(first) = BlockIndex::new(row) {
                    firsts.insert(first);
                }
            }
            self.each(at, old, &firsts, |block, value, _| {
                if value > 0.0 {
                    matching.set_row(block, u16::MAX);
                }
            })
        } else {
            self.each(at, old, set, |block, value, _| {
                if value > 0.0 {
                    matching.insert(block);
                }
            })
        };
        if done {
            set.intersect(&matching);
        } else {
            *set = BlockSet::EMPTY;
        }
    }

    /// Calls `each` for the blocks of `set` with the value of the expression and what its
    /// variables were changed to, `x`, `y` and `z` first. Answers `false` if an expression of the
    /// edit has failed; what was computed then does not count.
    pub fn each(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        set: &BlockSet,
        mut each: impl FnMut(BlockIndex, f64, &[f64]),
    ) -> bool {
        if self.shared.failure().is_some() {
            return false;
        }
        let mut variables = [0.0; 64];
        let count = 3 + self.more.len();
        variables[3..count].copy_from_slice(&self.more);
        let world = self.numbers.as_ref().map(|numbers| Surroundings {
            old,
            space: &self.space,
            numbers,
            reach: self.reach.blocks,
        });
        let mut own = Memory::new();
        let mut guard = self
            .expression
            .shares_memory()
            .then(|| self.shared.memory());
        let mut place = Place {
            at: at.block(BlockIndex::at(0, 0, 0)),
            random: self.random,
            world,
            shared: guard.as_deref_mut().unwrap_or(&mut own),
        };
        let mut run = |frame: &mut Frame| -> Result<(), ExprError> {
            for block in set.iter() {
                place.at = at.block(block);
                variables[..3].copy_from_slice(&self.space.of(place.at));
                if self.hidden != [false; 3] {
                    for (variable, _) in variables.iter_mut().zip(self.hidden).filter(|(_, h)| *h) {
                        *variable = 0.0;
                    }
                }
                let value = self
                    .expression
                    .run(frame, &variables[..count], &mut place)?;
                each(block, value, &frame.variables()[..count]);
            }
            Ok(())
        };
        let result = self.frames.lend(|| self.expression.frame(), &mut run);
        let Err(error) = result else {
            return true;
        };
        self.fail(error);
        false
    }

    /// What the edit shares.
    pub(crate) fn shared(&self) -> &Shared {
        &self.shared
    }

    /// Ends the edit because of this expression.
    pub(crate) fn fail(&self, error: ExprError) {
        self.shared.fail(Failure::Formula(Mistake {
            text: self.text.clone(),
            what: error.kind.text(),
            at: error.at,
        }));
    }

    /// The whole expression, to be marked as wrong.
    pub(crate) fn span(&self) -> Range<usize> {
        0..self.text.len()
    }

    /// Forgets what the expressions of the edit keep in the memory they share, so that computing
    /// starts from the beginning.
    pub(crate) fn forget(&self) {
        self.shared.memory().clear();
    }
}
