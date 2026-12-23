//! `//rotate`: turns the clipboard.

use souledit_core::common::state::{Axis, Turn};

use super::held;
use crate::common::args::{Or, Required, arguments};
use crate::common::caller::Caller;
use crate::common::fault::Fault;
use crate::common::kind::{Kind, Whole};
use crate::common::message::Message;
use crate::common::suggest::Offers;
use crate::{Command, Outcome, SenderKind};

/// Degrees that are quarter turns; the value is their number.
#[derive(Clone, Copy, Debug)]
struct Quarters;

impl Kind for Quarters {
    type Value = i32;

    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<i32, Fault> {
        let degrees = Whole(i32::MIN, i32::MAX).parse(text, caller)?;
        if degrees % 90 == 0 {
            Ok(degrees / 90)
        } else {
            Err(Fault::all(text, Message::new("clipboard.rotate.only-90")))
        }
    }

    fn suggest(&self, _: &dyn Caller, offers: &mut Offers<'_>) {
        for degrees in ["0", "90", "180", "270"] {
            offers.add(degrees);
        }
    }

    fn explain(&self) -> Message {
        Message::new("clipboard.rotate.degrees")
    }
}

arguments! {
    struct Input {
        y: i32 = Required(Quarters),
        x: i32 = Or(Quarters, "0"),
        z: i32 = Or(Quarters, "0"),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/rotate"],
    familiar: &[],
    permission: "souledit.clipboard.rotate",
    sender: SenderKind::Any,
    text: "clipboard.rotate",
    params: Input::PARAMS,
    run: |given, call| {
        let input = Input::read(given)?;
        let turn = Turn::around(Axis::Y, input.y)
            .then(Turn::around(Axis::X, input.x))
            .then(Turn::around(Axis::Z, input.z));
        let turned = held(call)?.turned(turn);
        call.session
            .change(|session| session.set_clipboard(Some(turned)));
        Ok(Outcome::reply(Message::new("clipboard.rotate.done")))
    },
};
