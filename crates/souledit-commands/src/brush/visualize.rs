//! `/visualize`: what the player sees of the next click with the brush in the hand.

use soulkit::arguments;
use soulkit::command::kind::Whole;
use soulkit::command::{Optional, Switch};
use soulkit::message::Message;

use super::held::change_with;
use crate::session::{Binding, Preview};
use crate::{Command, Hand, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        mode: Option<usize> = Optional(Whole(0_usize, 2)),
        off_hand: bool = Switch('h'),
    }
}

/// The modes by their numbers, with what is told about them.
const MODES: [(Preview, &str); 3] = [
    (Preview::None, "brush.visualize.none"),
    (Preview::Target, "brush.visualize.target"),
    (Preview::Blocks, "brush.visualize.blocks"),
];

fn set(binding: &mut Binding, mode: usize) -> Message {
    let (preview, text) = MODES[mode % MODES.len()];
    binding.preview = preview;
    Message::new(text)
}

/// Goes to the mode after or before the present one.
pub fn turn(binding: &mut Binding, forward: bool) -> Message {
    let mut modes = MODES.iter();
    let now = modes.position(|&(mode, _)| mode == binding.preview);
    let by = if forward { 1 } else { MODES.len() - 1 };
    set(binding, now.unwrap_or(0) + by)
}

pub const COMMAND: Command = Command::with(
    &["visualize", "vis"],
    "souledit.brush.visualize",
    |given, call| {
        let Input { mode, off_hand } = Input::read(given)?;
        change_with(call, Hand::of(off_hand), |binding| {
            Ok(match mode {
                Some(mode) => set(binding, mode),
                None => turn(binding, true),
            })
        })
    },
)
.text("brush.visualize")
.takes(Input::PARAMS)
.player();
