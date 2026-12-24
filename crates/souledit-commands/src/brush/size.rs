//! `/size`: the radius of the brush in the hand.

use soulkit::arguments;
use soulkit::command::{Required, Switch};
use soulkit::command::kind::SIZE;
use soulkit::message::Message;

use super::held::change_argument;
use crate::{Command, Hand, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Required(SIZE),
        off_hand: bool = Switch('h'),
    }
}

pub const COMMAND: Command = Command::with(&["size"], "souledit.brush.options.size", |given, call| {
        let Input { radius, off_hand } = Input::read(given)?;
        let radius = radius.to_string();
        let done = Message::new("brush.size.set").arg(radius.clone());
        change_argument(call, Hand::of(off_hand), ("radius", &radius), done, "brush.size.none")
    })
.text("brush.size")
.takes(Input::PARAMS)
.player();
