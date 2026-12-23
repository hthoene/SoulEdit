//! `/size`: the radius of the brush in the hand.

use super::held::change_argument;
use crate::common::args::{Required, arguments};
use crate::common::kind::SIZE;
use crate::common::message::Message;
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        radius: f64 = Required(SIZE),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["size"],
    familiar: &[],
    permission: "souledit.brush.options.size",
    sender: SenderKind::Player,
    text: "brush.size",
    params: Input::PARAMS,
    run: |given, call| {
        let radius = Input::read(given)?.radius.to_string();
        let done = Message::new("brush.size.set").arg(radius.clone());
        change_argument(call, ("radius", &radius), done, "brush.size.none")
    },
};
