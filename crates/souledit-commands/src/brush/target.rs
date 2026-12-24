//! `/target`: which place the view of the brush in the hand means.

use soulkit::arguments;
use soulkit::command::{Optional, Switch};
use soulkit::command::kind::Whole;
use soulkit::message::Message;

use super::held::change_with;
use crate::session::Aim;
use crate::{Command, Hand, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        mode: Option<usize> = Optional(Whole(0_usize, 3)),
        off_hand: bool = Switch('h'),
    }
}

/// The modes by their numbers, with what they are called.
pub const MODES: [(Aim, &str); 4] = [
    (Aim::Block, "brush.target.block"),
    (Aim::Pitch, "brush.target.pitch"),
    (Aim::Height, "brush.target.height"),
    (Aim::Side, "brush.target.side"),
];

/// The number of a mode.
pub fn number(aim: Aim) -> usize {
    let mut modes = MODES.iter();
    modes.position(|&(mode, _)| mode == aim).unwrap_or(0)
}

pub const COMMAND: Command = Command::with(
    &["target"],
    "souledit.brush.options.target",
    |given, call| {
        let Input { mode, off_hand } = Input::read(given)?;
        change_with(call, Hand::of(off_hand), |binding| {
            // The next one, if none is typed.
            let mode = mode.unwrap_or_else(|| (number(binding.target) + 1) % MODES.len());
            let (aim, text) = MODES[mode];
            binding.target = aim;
            Ok(Message::new("brush.target.set").arg(mode).arg(Message::new(text)))
        })
    },
)
.text("brush.target")
.takes(Input::PARAMS)
.player();
