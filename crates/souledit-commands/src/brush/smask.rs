//! `/smask`: which blocks the brush in the hand may place.

use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::message::Message;

use super::capture;
use super::held::change;
use crate::blocks::{BlockMask, Later};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        mask: Option<String> = Optional(Later(BlockMask)),
    }
}

pub const COMMAND: Command =
    Command::with(&["smask"], "souledit.brush.options.mask", |given, call| {
        let mask = Input::read(given)?.mask;
        let done = match &mask {
            Some(mask) => Message::new("brush.smask.set").arg(mask.clone()),
            None => Message::new("brush.smask.removed"),
        };
        change(call, done, |binding| {
            let captured = mask.as_deref().map(|mask| capture(call, mask));
            binding.source_captured = captured.transpose()?;
            binding.source_mask = mask;
            Ok(())
        })
    })
    .text("brush.smask")
    .takes(Input::PARAMS)
    .player();
