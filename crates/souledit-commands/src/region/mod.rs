//! Commands that change the selected region.

use crate::common::spec::area;

mod copies;

area! { faces, r#move, overlay, replace, set, smooth, stack, walls }

pub use smooth::{checked_iterations, smoothing};

#[cfg(test)]
mod tests;
