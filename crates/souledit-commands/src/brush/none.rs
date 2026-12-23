//! `/brush none`: the item in the hand is no brush any more.

use soulkit::message::Message;

use super::held;
use crate::{Command, Outcome, };

pub const COMMAND: Command = Command::with(&["none", "unbind"], "souledit.brush.none", |_, call| {
        let item = held::item(call)?;
        let bound = call
            .session
            .change(|session| session.bindings.remove(&item).is_some());
        Ok(Outcome::reply(if bound {
            Message::new("brush.none.done").arg(item)
        } else {
            Message::new("brush.none-held")
        }))
    })
.within(&super::GROUP)
.text("brush.none")
.player()
.familiar(&["none"]);
