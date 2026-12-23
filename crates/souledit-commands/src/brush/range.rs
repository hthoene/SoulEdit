//! `/range`: how far the brush in the hand reaches.

use super::held::change;
use crate::common::args::{Optional, arguments};
use crate::common::kind::Whole;
use crate::common::message::Message;
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        blocks: Option<u32> = Optional(Whole(1_u32, 1_000)),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["range"],
    familiar: &[],
    permission: "souledit.brush.options.range",
    sender: SenderKind::Player,
    text: "brush.range",
    params: Input::PARAMS,
    run: |given, call| {
        let range = Input::read(given)?.blocks;
        let most = call.settings.trace_range;
        if range.is_some_and(|range| range > most) {
            return Err(Message::new("common.out-of-range").arg(1).arg(most).into());
        }
        let done = Message::new("brush.range.set").arg(range.unwrap_or(most));
        change(call, done, |binding| {
            binding.range = range;
            Ok(())
        })
    },
};
