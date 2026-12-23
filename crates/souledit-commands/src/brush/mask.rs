//! `/mask`: limits the brush in the hand to some blocks.

use super::held::change;
use crate::blocks::{BlockMask, Later};
use crate::common::args::{Optional, arguments};
use crate::common::message::Message;
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        mask: Option<String> = Optional(Later(BlockMask)),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["mask"],
    familiar: &[],
    permission: "souledit.brush.options.mask",
    sender: SenderKind::Player,
    text: "brush.mask",
    params: Input::PARAMS,
    run: |given, call| {
        let mask = Input::read(given)?.mask;
        let done = match &mask {
            Some(mask) => Message::new("brush.mask.set").arg(mask.clone()),
            None => Message::new("brush.mask.removed"),
        };
        change(call, done, |binding| {
            binding.mask = mask;
            Ok(())
        })
    },
};
