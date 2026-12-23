//! What can be wrong with an expression, in its text or while it runs.

use std::fmt;
use std::ops::Range;

use super::{MAX_REPEATS, MAX_STEPS};
use crate::common::memory::{MEMORY_SIZE, OutsideMemory};
use crate::parse::{MAX_DISTANCE, Text};

/// Why an expression has no value, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExprError {
    /// The faulty bytes of the text; empty where something is missing.
    pub at: Range<usize>,
    /// What is wrong there.
    pub kind: ExprErrorKind,
}

/// What is wrong in an expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExprErrorKind {
    /// A value has to come here.
    NoValue,
    /// This text has to come here.
    Expected(&'static str),
    /// Nothing can go on with this here.
    Unexpected(String),
    /// Nothing was assigned to this name before.
    UnknownVariable(String),
    /// There is no function of this name.
    UnknownFunction(String),
    /// The function takes another number of values.
    WrongCount {
        /// The function.
        function: &'static str,
        /// The values it takes.
        values: &'static str,
    },
    /// Only a variable can be changed.
    NoVariable,
    /// The name stands for a fixed number.
    Constant(String),
    /// `break` and `continue` only make sense in a loop.
    OutsideLoop,
    /// Too many brackets inside each other.
    TooDeep,
    /// Too many operations, variables or numbers.
    TooLong,
    /// There are no blocks to ask for.
    NoWorld,
    /// A loop repeats more than [`MAX_REPEATS`] times.
    TooManyRepeats,
    /// It takes more than [`MAX_STEPS`] steps.
    TooManySteps,
    /// It asks for a block further away than [`MAX_DISTANCE`].
    TooFar,
    /// The blocks it fetches are spread over too large an area.
    TooScattered,
    /// The memory has no such place.
    OutsideMemory,
}

impl From<OutsideMemory> for ExprErrorKind {
    fn from(_: OutsideMemory) -> Self {
        Self::OutsideMemory
    }
}

impl ExprErrorKind {
    /// What a player is told.
    pub fn text(&self) -> Text {
        let (key, args) = match self {
            Self::NoValue => ("expression.error.no-value", vec![]),
            Self::Expected(text) => ("expression.error.expected", vec![(*text).to_owned()]),
            Self::Unexpected(text) => ("expression.error.unexpected", vec![text.clone()]),
            Self::UnknownVariable(name) => {
                ("expression.error.unknown-variable", vec![name.clone()])
            }
            Self::UnknownFunction(name) => {
                ("expression.error.unknown-function", vec![name.clone()])
            }
            Self::WrongCount { function, values } => (
                "expression.error.wrong-count",
                vec![format!("{function}({values})")],
            ),
            Self::NoVariable => ("expression.error.no-variable", vec![]),
            Self::Constant(name) => ("expression.error.constant", vec![name.clone()]),
            Self::OutsideLoop => ("expression.error.outside-loop", vec![]),
            Self::TooDeep => ("expression.error.too-deep", vec![]),
            Self::TooLong => ("expression.error.too-long", vec![]),
            Self::NoWorld => ("expression.error.no-world", vec![]),
            Self::TooManyRepeats => (
                "expression.error.too-many-repeats",
                vec![MAX_REPEATS.to_string()],
            ),
            Self::TooManySteps => (
                "expression.error.too-many-steps",
                vec![MAX_STEPS.to_string()],
            ),
            Self::TooFar => ("expression.error.too-far", vec![MAX_DISTANCE.to_string()]),
            Self::TooScattered => ("expression.error.too-scattered", vec![]),
            Self::OutsideMemory => (
                "expression.error.outside-memory",
                vec![(MEMORY_SIZE - 1).to_string()],
            ),
        };
        Text { key, args }
    }
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} at byte {}", self.kind, self.at.start)
    }
}

impl std::error::Error for ExprError {}
