//! `/transform`: where and how the brush in the hand places its blocks.

use soulkit::arguments;
use soulkit::command::{Optional, Switch};
use soulkit::message::Message;

use super::capture;
use super::held::change;
use crate::blocks::{BlockTransform, Later};
use crate::{Command, Hand, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        transform: Option<String> = Optional(Later(BlockTransform)),
        off_hand: bool = Switch('h'),
    }
}

pub const COMMAND: Command = Command::with(&["transform"], "souledit.brush.options.transform", |given, call| {
        let Input { transform, off_hand } = Input::read(given)?;
        let done = match &transform {
            Some(transform) => Message::new("brush.transform.set").arg(transform.clone()),
            None => Message::new("brush.transform.removed"),
        };
        change(call, Hand::of(off_hand), done, |binding| {
            binding.transform_captured = transform.as_deref().map(|transform| capture(call, transform)).transpose()?;
            binding.transform = transform;
            Ok(())
        })
    })
.text("brush.transform")
.takes(Input::PARAMS)
.player();
