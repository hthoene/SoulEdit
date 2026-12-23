//! Commands that change the selected region.

use soulkit::area;

use crate::Command;

mod copies;

area! { Command: faces, r#move, overlay, replace, set, smooth, stack, walls }

pub use smooth::{checked_iterations, smoothing};

#[cfg(test)]
mod tests;
