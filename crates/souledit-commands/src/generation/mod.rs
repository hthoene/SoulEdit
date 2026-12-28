//! Commands that build shapes and let things grow.

use soulkit::area;

use crate::Command;

mod building;
mod formula;

area! { Command:
    caves, cone, cyl, feature, forestgen, generate, generatebiome, hcyl, hpyramid, hsphere, image, ore, ores,
    pumpkins, pyramid, sphere, structure,
}

#[cfg(test)]
mod tests;
