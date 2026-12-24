//! `//rotate`: turns the clipboard.

use souledit_core::common::slant::Pose;
use souledit_core::common::state::Axis;
use soulkit::arguments;
use soulkit::command::{Caller, Fault, Kind, Offers, Or, Required};
use soulkit::command::kind::Decimal;
use soulkit::message::Message;

use super::turn;
use crate::{Command, Outcome, SoulEdit};

/// Any angle in degrees.
#[derive(Clone, Copy, Debug)]
struct Degrees;

impl Kind<SoulEdit> for Degrees {
    type Value = f64;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<f64, Fault> {
        // Beyond that nobody means an angle.
        Decimal(-1e6, 1e6).parse(text, caller)
    }

    fn suggest(&self, _: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        for degrees in ["0", "45", "90", "180", "270"] {
            offers.add(degrees);
        }
    }

    fn explain(&self) -> Message {
        Message::new("clipboard.rotate.degrees")
    }
}

arguments! {
    struct Input for SoulEdit {
        y: f64 = Required(Degrees),
        x: f64 = Or(Degrees, "0"),
        z: f64 = Or(Degrees, "0"),
    }
}

pub const COMMAND: Command = Command::with(&["/rotate"], "souledit.clipboard.rotate", |given, call| {
        let input = Input::read(given)?;
        let all = Pose::around(Axis::Y, input.y)
            .then(Pose::around(Axis::X, input.x))
            .then(Pose::around(Axis::Z, input.z));
        turn(call, all)?;
        Ok(Outcome::reply(Message::new("clipboard.rotate.done")))
    })
.text("clipboard.rotate")
.takes(Input::PARAMS);
