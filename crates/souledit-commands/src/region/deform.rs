//! `//deform`: moves the blocks of the region by a formula.

use std::sync::Arc;

use souledit_core::common::context::Context;
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::expr::{Formula, Space, Variables};
use souledit_core::op::Deform;
use soulkit::arguments;
use soulkit::command::{Required, Switch};
use soulkit::message::Message;

use crate::clipboard::pasting::finished;
use crate::clipboard::{air, held};
use crate::edit::{Region, WORLD_EDGE};
use crate::expression::{self, Coordinates, fault};
use crate::{Call, Command, Failure, Outcome, SoulEdit, Tell};

/// What the formula works with.
pub const VARIABLES: Variables<'static> = Variables {
    names: &["x", "y", "z"],
    world: true,
};

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input for SoulEdit {
        world: bool = Switch('r'),
        placement: bool = Switch('o'),
        center: bool = Switch('c'),
        clipboard: bool = Switch('l'),
        expression: String = Required(expression::Formula(VARIABLES)),
    }
}

/// Moves the blocks of a region by a formula in these coordinates.
pub fn deforming(
    call: &Call<'_>,
    region: &Region,
    (expression, space): (&str, Space),
    context: &Context,
) -> Result<Deform, Failure> {
    let formula = Formula::parse(expression, space, &[], context);
    let heights = call.host.heights(&region.world);
    let heights =
        heights.ok_or_else(|| Message::new("common.edit.world-gone").arg(region.world.clone()))?;
    Ok(Deform {
        shape: Arc::clone(&region.shape),
        formula: formula.map_err(|error| fault(error).what)?,
        world: BlockBox::new(
            BlockPos::new(-WORLD_EDGE, *heights.start(), -WORLD_EDGE),
            BlockPos::new(WORLD_EDGE - 1, *heights.end(), WORLD_EDGE - 1),
        ),
        air: air(&context.states)?,
    })
}

pub const COMMAND: Command = Command::with(&["/deform"], "souledit.region.deform", |given, call| {
    let region = call.region()?;
    let input = Input::read(given)?;
    let coordinates = Coordinates {
        world: input.world,
        placement: input.placement,
        center: input.center,
    };
    let area = call.session.with(|session| session.selections.shape(&region.world))?;
    let space = coordinates.space(&area.bounds(), || call.placement(&region.world))?;
    let context = call.context()?;
    let deform = deforming(call, &region, (&input.expression, space), context)?;
    if !input.clipboard {
        return call.edit(region, deform.into_operation());
    }
    let held = held(call)?;
    let origin = held.clipboard.origin();
    let space = coordinates.space(&held.bounds_at(origin), || Ok(origin))?;
    let operation = deform.from_clipboard(&held, space, &context.states);
    call.may_wait(call.sender)?;
    let mut edit = call.new_edit(region, operation)?;
    let (outside, is_recorded) = (edit.outside, edit.recording.is_some());
    edit.tell = Some(Tell::new(move |summary| {
        finished(&held, summary, outside, is_recorded)
    }));
    Ok(Outcome::Edit(edit))
})
.text("region.deform")
.takes(Input::PARAMS);
