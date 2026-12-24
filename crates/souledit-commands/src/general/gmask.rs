//! `//gmask`: which blocks the edits of this session may change.

use soulkit::arguments;
use soulkit::command::Optional;

use crate::blocks::{AsTyped, BlockMask};
use crate::global_mask::{self, Which};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        mask: Option<String> = Optional(AsTyped(BlockMask)),
    }
}

pub const COMMAND: Command = Command::with(&["gmask"], "souledit.global-mask", |given, call| {
        global_mask::set(call, Which::Target, Input::read(given)?.mask)
    })
.text("general.gmask")
.takes(Input::PARAMS);
