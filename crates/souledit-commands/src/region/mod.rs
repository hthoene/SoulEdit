//! Commands that change the selected region.

use crate::common::spec::area;

area! { replace, set, smooth }

pub use smooth::{checked_iterations, smoothing};

#[cfg(test)]
mod tests;
