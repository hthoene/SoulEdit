//! Commands that help while building. Most of them work around the place `/placement` has chosen.

mod connected;
pub mod nearby;
mod removing;

use soulkit::area;

use crate::Command;

area! { Command:
    butcher,
    calc,
    drain,
    extinguish,
    fill,
    fillr,
    fixlava,
    fixwater,
    green,
    remove,
    removeabove,
    removebelow,
    removenear,
    replacenear,
    snow,
    thaw,
}

#[cfg(test)]
mod removing_tests;
#[cfg(test)]
mod tests;
