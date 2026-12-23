//! `/superpickaxe area`: all blocks of the same kind around break.

use super::{GROUP, Reach, choose, range};
use crate::Command;
use crate::session::PickaxeMode;

pub const COMMAND: Command =
    Command::with(&["area"], "souledit.superpickaxe.area", |given, call| {
        let range = range(given, call)?;
        Ok(choose(call, PickaxeMode::Area(range), "pickaxe.area.done"))
    })
    .within(&GROUP)
    .text("pickaxe.area")
    .takes(Reach::PARAMS)
    .player();
