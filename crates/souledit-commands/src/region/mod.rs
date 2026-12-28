//! Commands that change the selected region.

use soulkit::area;

use crate::Command;

mod copies;

area! {
    Command: center, curve, deform, faces, fall, fixlighting, flora, forest, hollow, lay, line, r#move,
    naturalize, overlay, regen, replace, revolve, set, smooth, snowsmooth, stack, update, walls
}

pub use deform::{VARIABLES, deforming};
pub use smooth::{checked_iterations, smoothing};
pub use snowsmooth::snow_smoothing;

#[cfg(test)]
mod tests;
