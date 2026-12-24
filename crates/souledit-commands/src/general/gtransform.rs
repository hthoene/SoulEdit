//! `//gtransform`: where and how the edits of this session place their blocks.

use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::message::Message;

use crate::blocks::{BlockTransform, Later};
use crate::brush::capture;
use crate::global_transform::GlobalTransform;
use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        transform: Option<String> = Optional(Later(BlockTransform)),
    }
}

pub const COMMAND: Command = Command::with(&["/gtransform"], "souledit.global-transform", |given, call| {
        let text = Input::read(given)?.transform;
        let done = match &text {
            Some(text) => Message::new("general.gtransform.set").arg(&**text),
            None => Message::new("general.gtransform.removed"),
        };
        let captured = text.as_deref().map(|text| capture(call, text)).transpose()?;
        let transform = text.map(|text| GlobalTransform { text, captured });
        call.session.change(|session| session.global_transform = transform);
        Ok(Outcome::reply(done))
    })
.text("general.gtransform")
.takes(Input::PARAMS);
