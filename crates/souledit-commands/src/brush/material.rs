//! `/material`: the pattern of the brush in the hand.

use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::Message;

use super::held::change_argument;
use crate::blocks::{BlockPattern, Later};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: String = Required(Later(BlockPattern)),
    }
}

pub const COMMAND: Command = Command::with(&["material", "mat"], "souledit.brush.options.material", |given, call| {
        let pattern = Input::read(given)?.pattern;
        let done = Message::new("brush.material.set").arg(pattern);
        // As typed, with its quotes. It is the only argument.
        let typed = ("pattern", call.line.trim());
        change_argument(call, typed, done, "brush.material.none")
    })
.text("brush.material")
.takes(Input::PARAMS)
.player();
