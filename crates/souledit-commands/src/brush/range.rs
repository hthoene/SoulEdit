//! `/range`: how far the brush in the hand reaches.

use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::command::kind::Whole;
use soulkit::message::Message;

use super::held::change;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        blocks: Option<u32> = Optional(Whole(1_u32, 1_000)),
    }
}

pub const COMMAND: Command = Command::with(&["range"], "souledit.brush.options.range", |given, call| {
        let range = Input::read(given)?.blocks;
        let most = call.settings.trace.max_range;
        if range.is_some_and(|range| range > most) {
            return Err(Message::new("common.out-of-range").arg(1).arg(most).into());
        }
        let done = Message::new("brush.range.set").arg(range.unwrap_or(most));
        change(call, done, |binding| {
            binding.range = range;
            Ok(())
        })
    })
.text("brush.range")
.takes(Input::PARAMS)
.player();
