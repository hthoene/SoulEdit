//! `/superpickaxe recursive`: the connected blocks of the same kind break.

use super::{GROUP, Reach, choose, range};
use crate::Command;
use crate::session::PickaxeMode;

pub const COMMAND: Command = Command::with(
    &["recursive", "recur"],
    "souledit.superpickaxe.recursive",
    |given, call| {
        let range = range(given, call)?;
        let mode = PickaxeMode::Recursive(range);
        Ok(choose(call, mode, "pickaxe.recursive.done"))
    },
)
.within(&GROUP)
.text("pickaxe.recursive")
.takes(Reach::PARAMS)
.player();
