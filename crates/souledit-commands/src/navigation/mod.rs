//! Commands that move the player, and the clicks of the wand to move with.

mod floors;
mod hold;
mod room;
#[cfg(test)]
mod tests;

use soulkit::area;

use crate::{Answer, Call, Command};

area! { Command: ascend, ceil, descend, jumpto, thru, unstuck, up }

/// No world of the game is taller.
const TALLEST: i32 = 4064;

/// The permission a click with the wand needs.
pub const fn wand_permission(is_left: bool) -> &'static str {
    if is_left {
        "souledit.navigation.jumpto.wand"
    } else {
        "souledit.navigation.thru.wand"
    }
}

/// The command that a click with the wand stands for.
pub fn wand_command(is_left: bool) -> &'static Command {
    static JUMPTO: Command = jumpto::COMMAND;
    static THRU: Command = thru::COMMAND;
    if is_left { &JUMPTO } else { &THRU }
}

/// Does what a click with the wand does: goes to a block at most `range` blocks away, or through
/// a wall.
pub fn click(call: &Call<'_>, is_left: bool, range: u32) -> Answer {
    if is_left {
        jumpto::jump(call, range)
    } else {
        thru::pass(call)
    }
}
