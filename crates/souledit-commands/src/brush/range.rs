//! `/range`: how far the brush in the hand reaches.

use soulkit::arguments;
use soulkit::command::{Optional, Switch};
use soulkit::command::kind::Whole;
use soulkit::message::Message;

use super::held::change;
use crate::{Command, Hand, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        blocks: Option<u32> = Optional(Whole(1_u32, 1_000)),
        off_hand: bool = Switch('h'),
    }
}

pub const COMMAND: Command = Command::with(&["range"], "souledit.brush.options.range", |given, call| {
        let Input { blocks: range, off_hand } = Input::read(given)?;
        let most = call.settings.trace.max_range;
        if range.is_some_and(|range| range > most) {
            return Err(Message::new("common.out-of-range").arg(1).arg(most).into());
        }
        let done = Message::new("brush.range.set").arg(range.unwrap_or(most));
        change(call, Hand::of(off_hand), done, |binding| {
            binding.range = range;
            Ok(())
        })
    })
.text("brush.range")
.takes(Input::PARAMS)
.player();
