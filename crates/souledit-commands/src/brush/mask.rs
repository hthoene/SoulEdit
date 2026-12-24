//! `/mask`: limits the brush in the hand to some blocks.

use soulkit::arguments;
use soulkit::command::{Optional, Switch};
use soulkit::message::Message;

use super::capture;
use super::held::change;
use crate::blocks::{BlockMask, Later};
use crate::{Command, Hand, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        mask: Option<String> = Optional(Later(BlockMask)),
        off_hand: bool = Switch('h'),
    }
}

pub const COMMAND: Command = Command::with(&["mask"], "souledit.brush.options.mask", |given, call| {
        let Input { mask, off_hand } = Input::read(given)?;
        let done = match &mask {
            Some(mask) => Message::new("brush.mask.set").arg(mask.clone()),
            None => Message::new("brush.mask.removed"),
        };
        change(call, Hand::of(off_hand), done, |binding| {
            binding.mask_captured = mask.as_deref().map(|mask| capture(call, mask)).transpose()?;
            binding.mask = mask;
            Ok(())
        })
    })
.text("brush.mask")
.takes(Input::PARAMS)
.player();
