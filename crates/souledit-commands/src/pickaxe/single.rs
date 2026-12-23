//! `/superpickaxe single`: only the block that is hit breaks.

use super::{GROUP, choose};
use crate::Command;
use crate::session::PickaxeMode;

pub const COMMAND: Command = Command::with(&["single"], "souledit.superpickaxe", |_, call| {
    Ok(choose(call, PickaxeMode::Single, "pickaxe.single.done"))
})
.within(&GROUP)
.text("pickaxe.single")
.player();
