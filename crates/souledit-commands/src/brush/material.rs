//! `/material`: the pattern of the brush in the hand.

use super::held::change_argument;
use crate::blocks::{BlockPattern, Later};
use crate::common::args::{Required, arguments};
use crate::common::message::Message;
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        pattern: String = Required(Later(BlockPattern)),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["material", "mat"],
    familiar: &[],
    permission: "souledit.brush.options.material",
    sender: SenderKind::Player,
    text: "brush.material",
    params: Input::PARAMS,
    run: |given, call| {
        let pattern = Input::read(given)?.pattern;
        let done = Message::new("brush.material.set").arg(pattern);
        // As typed, with its quotes. It is the only argument.
        let typed = ("pattern", call.line.trim());
        change_argument(call, typed, done, "brush.material.none")
    },
};
