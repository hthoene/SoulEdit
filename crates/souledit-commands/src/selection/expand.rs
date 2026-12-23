//! `//expand`: moves sides of the selection outwards.

use souledit_core::common::shape::Sides;
use soulkit::arguments;
use soulkit::command::{Caller, Fault, Kind, Offers, Optional, Required};
use soulkit::command::direction::Direction;
use soulkit::command::kind::{Diagonals, Directions, Whole};
use soulkit::message::Message;

use super::change::{FARTHEST, reshape, together, towards};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        amount: Amount = Required(BlocksOrVert),
        reverse: Option<i32> = Optional(Blocks("selection.expand.negative")),
        directions: Option<Vec<Direction>> = Optional(Directions(Diagonals::Yes)),
    }
}

pub const COMMAND: Command = Command::with(&["/expand"], "souledit.selection.expand", |given, call| {
        let input = Input::read(given)?;
        let done = Message::new("selection.expand.done");
        let Amount::Blocks(amount) = input.amount else {
            let world = call.world()?;
            let heights = call.host.heights(&world);
            let heights =
                heights.ok_or_else(|| Message::new("common.edit.world-gone").arg(world))?;
            return reshape(call, done, |selection| {
                let area = selection.region()?.bounds();
                // A selection that reaches out of the world does not shrink.
                let low = area.min().y.min(*heights.start());
                let high = area.max().y.max(*heights.end());
                selection.resize(&Sides::to_heights(&area, low, high))
            });
        };
        let reverse = input.reverse.unwrap_or(0);
        let directions = towards(call, input.directions)?;
        let sides = together(&directions, |to| Sides::expand(to, amount, reverse));
        reshape(call, done, |selection| selection.resize(&sides))
    })
.text("selection.expand")
.takes(Input::PARAMS);

/// How far the sides move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Amount {
    /// By some blocks.
    Blocks(i32),
    /// To the bottom and the top of the world.
    Vert,
}

/// A number of blocks or `vert`.
#[derive(Clone, Copy, Debug)]
struct BlocksOrVert;

impl Kind<SoulEdit> for BlocksOrVert {
    type Value = Amount;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<Amount, Fault> {
        if text.eq_ignore_ascii_case("vert") {
            return Ok(Amount::Vert);
        }
        let blocks = Blocks("selection.expand.negative");
        Kind::parse(&blocks, text, caller).map(Amount::Blocks)
    }

    fn suggest(&self, _: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offers.add("vert");
    }

    fn explain(&self) -> Message {
        Message::new("selection.expand.amount")
    }
}

/// A number of blocks by which a side moves. A negative one is an error with this text.
#[derive(Clone, Copy, Debug)]
pub struct Blocks(pub &'static str);

const RANGE: Whole<i32> = Whole(0, FARTHEST);

impl Kind<SoulEdit> for Blocks {
    type Value = i32;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<i32, Fault> {
        if text.starts_with('-') && self.fits(text, caller) {
            return Err(Fault::all(text, Message::new(self.0)));
        }
        Kind::parse(&RANGE, text, caller)
    }

    fn suggest(&self, _: &dyn Caller<SoulEdit>, _: &mut Offers<'_>) {}

    fn explain(&self) -> Message {
        Kind::<SoulEdit>::explain(&RANGE)
    }

    fn fits(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> bool {
        Kind::fits(&RANGE, text, caller)
    }
}
