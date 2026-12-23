//! Expressions: the small calculating language of `//calc`, of the `=` mask and pattern, and of
//! everything that shapes blocks by a formula.
//!
//! A text is compiled once ([`Expression`]) and then run for each block without taking memory.
//! [`Formula`] does that for whole sections: with [`Formula::retain`] for "is the block part of
//! it", with [`Formula::each`] for the value and what the variables were changed to.
//!
//! A new function of numbers is one line in `functions.rs`.

mod compile;
mod error;
mod formula;
mod functions;
mod memory;
mod op;
mod run;
mod space;
mod token;

pub use compile::{Expression, Variables};
pub use error::{ExprError, ExprErrorKind};
pub use formula::{Failure, Formula, Shared};
pub use memory::Memory;
pub use run::{Frame, Place, Surroundings};
pub use space::Space;
pub use token::assigns;
pub(crate) use token::length;

/// How often a loop may repeat each time it is entered.
pub const MAX_REPEATS: u32 = 256;

/// How many steps one evaluation may take. A pass of a loop counts as many as it has operations.
pub const MAX_STEPS: u32 = 100_000;

#[cfg(test)]
mod tests;
