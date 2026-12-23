//! `/size`: the radius of the brush in the hand.

use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::SIZE;
use soulkit::message::Message;

use super::held::change_argument;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Required(SIZE),
    }
}

pub const COMMAND: Command = Command::with(&["size"], "souledit.brush.options.size", |given, call| {
        let radius = Input::read(given)?.radius.to_string();
        let done = Message::new("brush.size.set").arg(radius.clone());
        change_argument(call, ("radius", &radius), done, "brush.size.none")
    })
.text("brush.size")
.takes(Input::PARAMS)
.player();
