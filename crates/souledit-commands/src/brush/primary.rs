//! `/primary`: the brush of the right button.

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
    &["primary"],
    "souledit.brush.options.primary",
    |given, call| bind(call, Input::read(given)?.brush, false),
)
.text("brush.primary")
.takes(Input::PARAMS)
.player();
