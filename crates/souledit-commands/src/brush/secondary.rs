//! `/secondary`: the brush of the left button.

use soulkit::arguments;
use soulkit::command::Optional;

use super::side::{BrushLine, Typed, bind};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        brush: Option<Typed> = Optional(BrushLine),
    }
}

pub const COMMAND: Command = Command::with(
    &["secondary"],
    "souledit.brush.options.secondary",
    |given, call| bind(call, Input::read(given)?.brush, true),
)
.text("brush.secondary")
.takes(Input::PARAMS)
.player();
