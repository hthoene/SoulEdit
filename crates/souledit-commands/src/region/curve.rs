//! `//curve`: draws a smooth curve through the points of the selection.

use souledit_core::common::shape::{Path, Selection};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::SIZE;
use soulkit::command::{Or, Required, Switch};
use soulkit::message::Message;

use crate::blocks::BlockPattern;
use crate::paths::draw;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        thickness: f64 = Or(SIZE, "0"),
        hollow: bool = Switch('h'),
    }
}

pub const COMMAND: Command = Command::with(&["/curve"], "souledit.region.curve", |given, call| {
    let world = call.world()?;
    let points = call.session.with(|session| {
        // Says what is missing.
        session.selections.shape(&world)?;
        match session.selections.get(&world) {
            Some(Selection::Convex(selection)) => Ok(selection.points.clone()),
            _ => Err(Message::new("region.curve.other-shape")),
        }
    })?;
    if points.len() < 2 {
        let few = Message::new("common.selection.few-points");
        return Err(few.arg(2).arg(points.len()).into());
    }
    let input = Input::read(given)?;
    let path = (&points[..], input.thickness, Path::curved as _);
    let place = (world, &call.context()?.shared);
    let (region, operation) = draw(call, place, path, input.hollow, input.pattern)?;
    call.edit(region, operation)
})
.text("region.curve")
.takes(Input::PARAMS);
