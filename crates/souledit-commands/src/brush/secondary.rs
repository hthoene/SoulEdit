//! `/secondary`: the brush of the left button.

use soulkit::arguments;
use soulkit::command::{Optional, Switch};

use super::side::{BrushLine, Typed, bind};
use crate::{Command, Hand, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        off_hand: bool = Switch('h'),
        brush: Option<Typed> = Optional(BrushLine { with_ours: true }),
    }
}

pub const COMMAND: Command = Command::with(
    &["secondary"],
    "souledit.brush.options.secondary",
    |given, call| {
        let Input { off_hand, brush } = Input::read(given)?;
        bind(call, Hand::of(off_hand), brush, true)
    },
)
.text("brush.secondary")
.takes(Input::PARAMS)
.player();
