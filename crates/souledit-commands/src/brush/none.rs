//! `/brush none`: the item in the hand is no brush any more.

use soulkit::arguments;
use soulkit::command::Switch;
use soulkit::message::Message;

use super::held;
use crate::{Command, Hand, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        off_hand: bool = Switch('h'),
    }
}

pub const COMMAND: Command = Command::with(&["none", "unbind"], "souledit.brush.none", |given, call| {
        let hand = Hand::of(Input::read(given)?.off_hand);
        let item = held::item(call, hand)?;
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
.takes(Input::PARAMS)
.player();
