//! `/material`: the pattern of the brush in the hand.

use soulkit::arguments;
use soulkit::command::{Required, Switch};
use soulkit::message::Message;

use super::held::change_argument;
use crate::blocks::{BlockPattern, Later};
use crate::{Command, Hand, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: String = Required(Later(BlockPattern)),
        off_hand: bool = Switch('h'),
    }
}

pub const COMMAND: Command = Command::with(&["material", "mat"], "souledit.brush.options.material", |given, call| {
        let Input { pattern, off_hand } = Input::read(given)?;
        let done = Message::new("brush.material.set").arg(pattern);
        // As typed, with its quotes. It is the only argument besides the flag.
        let typed = call.line.trim();
        let typed = typed.strip_prefix("-h ").unwrap_or(typed);
        let typed = typed.strip_suffix(" -h").unwrap_or(typed).trim();
        change_argument(call, Hand::of(off_hand), ("pattern", typed), done, "brush.material.none")
    })
.text("brush.material")
.takes(Input::PARAMS)
.player();
