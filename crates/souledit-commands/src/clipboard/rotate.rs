//! `//rotate`: turns the clipboard.

use souledit_core::common::state::{Axis, Turn};
use soulkit::arguments;
use soulkit::command::{Caller, Fault, Kind, Offers, Or, Required};
use soulkit::command::kind::Whole;
use soulkit::message::Message;

use super::held;
use crate::{Command, Outcome, SoulEdit};

/// Degrees that are quarter turns; the value is their number.
#[derive(Clone, Copy, Debug)]
struct Quarters;

impl Kind<SoulEdit> for Quarters {
    type Value = i32;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<i32, Fault> {
        let degrees = Whole(i32::MIN, i32::MAX).parse(text, caller)?;
        if degrees % 90 == 0 {
            Ok(degrees / 90)
        } else {
            Err(Fault::all(text, Message::new("clipboard.rotate.only-90")))
        }
    }

    fn suggest(&self, _: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        for degrees in ["0", "90", "180", "270"] {
            offers.add(degrees);
        }
    }

    fn explain(&self) -> Message {
        Message::new("clipboard.rotate.degrees")
    }
}

arguments! {
    struct Input for SoulEdit {
        y: i32 = Required(Quarters),
        x: i32 = Or(Quarters, "0"),
        z: i32 = Or(Quarters, "0"),
    }
}

pub const COMMAND: Command = Command::with(&["/rotate"], "souledit.clipboard.rotate", |given, call| {
        let input = Input::read(given)?;
        let turn = Turn::around(Axis::Y, input.y)
            .then(Turn::around(Axis::X, input.x))
            .then(Turn::around(Axis::Z, input.z));
        let turned = held(call)?.turned(turn);
        call.session
            .change(|session| session.set_clipboard(Some(turned)));
        Ok(Outcome::reply(Message::new("clipboard.rotate.done")))
    })
.text("clipboard.rotate")
.takes(Input::PARAMS);
