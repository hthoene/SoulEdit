//! `//line`: draws straight lines through the points of the selection.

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

pub const COMMAND: Command = Command::with(&["/line"], "souledit.region.line", |given, call| {
    let world = call.world()?;
    let points = call.session.with(|session| {
        // Says what is missing.
        session.selections.shape(&world)?;
        match session.selections.get(&world) {
            Some(
                selection @ (Selection::Cuboid(_) | Selection::Extend(_) | Selection::Convex(_)),
            ) => Ok(selection.points()),
            _ => Err(Message::new("region.line.other-shape")),
        }
    })?;
    let input = Input::read(given)?;
    let path = (&points[..], input.thickness, Path::straight as _);
    let place = (world, &call.context()?.shared);
    let (region, operation) = draw(call, place, path, input.hollow, input.pattern)?;
    call.edit(region, operation)
})
.text("region.line")
.takes(Input::PARAMS);
