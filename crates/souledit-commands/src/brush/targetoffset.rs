//! `/targetoffset`: how far above the target the brush in a hand works.

use soulkit::arguments;
use soulkit::command::kind::Whole;
use soulkit::command::{Or, Switch};
use soulkit::message::Message;

use super::held::change;
use crate::{Command, Hand, SoulEdit};

/// As far as a world can be high.
const MOST: i32 = 4_064;

arguments! {
    struct Input for SoulEdit {
        blocks: i32 = Or(Whole(-MOST, MOST), "0"),
        off_hand: bool = Switch('h'),
    }
}

pub const COMMAND: Command = Command::with(
    &["targetoffset"],
    "souledit.brush.options.targetoffset",
    |given, call| {
        let Input { blocks, off_hand } = Input::read(given)?;
        let done = match blocks {
            0 => Message::new("brush.targetoffset.none"),
            1.. => Message::new("brush.targetoffset.above").arg(blocks),
            _ => Message::new("brush.targetoffset.below").arg(blocks.unsigned_abs()),
        };
        change(call, Hand::of(off_hand), done, |binding| {
            binding.target_offset = blocks;
            Ok(())
        })
    },
)
.text("brush.targetoffset")
.takes(Input::PARAMS)
.player();
