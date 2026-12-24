//! `//gsmask`: which blocks the edits of this session may place.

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

pub const COMMAND: Command = Command::with(&["gsmask"], "souledit.global-mask", |given, call| {
        global_mask::set(call, Which::Source, Input::read(given)?.mask)
    })
.text("general.gsmask")
.takes(Input::PARAMS);
