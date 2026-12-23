//! `/brush none`: the item in the hand is no brush any more.

use super::held;
use crate::common::message::Message;
use crate::{Command, Outcome, SenderKind};

pub const COMMAND: Command = Command {
    group: Some(&super::GROUP),
    names: &["none", "unbind"],
    familiar: &["none"],
    permission: "souledit.brush.none",
    sender: SenderKind::Player,
    text: "brush.none",
    params: &[],
    run: |_, call| {
        let item = held::item(call)?;
        let bound = call
            .session
            .change(|session| session.bindings.remove(&item).is_some());
        Ok(Outcome::reply(if bound {
            Message::new("brush.none.done").arg(item)
        } else {
            Message::new("brush.none-held")
        }))
    },
};
