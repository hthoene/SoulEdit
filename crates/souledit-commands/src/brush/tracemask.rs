//! `/tracemask`: what the view of the brush in the hand stops at.

use souledit_core::trace::can_stop_view;

use super::held::change;
use crate::blocks::{BlockMask, Later, before_click};
use crate::common::args::{Optional, arguments};
use crate::common::caller::InContext;
use crate::common::kind::Kind;
use crate::common::message::Message;
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        mask: Option<String> = Optional(Later(BlockMask)),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["tracemask", "targetmask"],
    familiar: &[],
    permission: "souledit.brush.options.tracemask",
    sender: SenderKind::Player,
    text: "brush.tracemask",
    params: Input::PARAMS,
    run: |given, call| {
        let mask = Input::read(given)?.mask;
        if let Some(text) = &mask {
            let caller = InContext {
                caller: call.host,
                context: before_click(call.context()?),
            };
            if !can_stop_view(Kind::parse(&BlockMask, text, &caller)?.reach()) {
                return Err(Message::new("brush.tracemask.too-far").into());
            }
        }
        let done = match &mask {
            Some(mask) => Message::new("brush.tracemask.set").arg(mask.clone()),
            None => Message::new("brush.tracemask.removed"),
        };
        change(call, done, |binding| {
            binding.trace_mask = mask;
            Ok(())
        })
    },
};
