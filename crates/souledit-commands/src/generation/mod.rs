//! Commands that build shapes and let things grow.

use soulkit::area;

use crate::Command;

mod building;
mod formula;

area! { Command:
    caves, cone, cyl, forestgen, generate, generatebiome, hcyl, hpyramid, hsphere, image, ore, ores, pumpkins,
    pyramid, sphere,
}

#[cfg(test)]
mod tests;
