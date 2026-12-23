//! Commands that help while building. Most of them work around the place `/placement` has chosen.

mod connected;
mod nearby;

use soulkit::area;

use crate::Command;

area! { Command:
    calc,
    drain,
    extinguish,
    fill,
    fillr,
    fixlava,
    fixwater,
    green,
    removeabove,
    removebelow,
    removenear,
    replacenear,
    snow,
    thaw,
}

#[cfg(test)]
mod tests;
