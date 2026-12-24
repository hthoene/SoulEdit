//! `/tracemask`: what the view of the brush in the hand stops at.

use souledit_core::trace::can_stop_view;
use soulkit::arguments;
use soulkit::command::{Kind, Optional};
use soulkit::command::caller::WithOwn;
use soulkit::message::Message;

use super::capture;
use super::held::change;
use crate::blocks::{BlockMask, Later, before_click};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        mask: Option<String> = Optional(Later(BlockMask)),
    }
}

pub const COMMAND: Command = Command::with(&["tracemask", "targetmask"], "souledit.brush.options.tracemask", |given, call| {
        let mask = Input::read(given)?.mask;
        if let Some(text) = &mask {
            let caller = WithOwn {
                caller: call.host,
                own: call.host.own().within(before_click(call.context()?)),
            };
            let reach = Kind::parse(&BlockMask, text, &caller)?.reach();
            if reach.foreign {
                return Err(Message::new("brush.tracemask.foreign").into());
            }
            if !can_stop_view(reach) {
                return Err(Message::new("brush.tracemask.too-far").into());
            }
        }
        let done = match &mask {
            Some(mask) => Message::new("brush.tracemask.set").arg(mask.clone()),
            None => Message::new("brush.tracemask.removed"),
        };
        change(call, done, |binding| {
            binding.trace_captured = mask.as_deref().map(|mask| capture(call, mask)).transpose()?;
            binding.trace_mask = mask;
            Ok(())
        })
    })
.text("brush.tracemask")
.takes(Input::PARAMS)
.player();
