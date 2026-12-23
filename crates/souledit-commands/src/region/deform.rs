//! `//deform`: moves the blocks of the region by a formula.

use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::expr::{Formula, Space, Variables};
use souledit_core::op::Deform;
use soulkit::arguments;
use soulkit::command::{Required, Switch};
use soulkit::message::Message;

use crate::clipboard::pasting::finished;
use crate::clipboard::{air, held};
use crate::edit::WORLD_EDGE;
use crate::expression::{self, fault};
use crate::{Command, Outcome, SoulEdit, Tell};

const VARIABLES: Variables<'static> = Variables {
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

impl Input {
    /// The coordinates of the formula in a box. `origin` is where `-o` counts from.
    fn space(&self, area: &BlockBox, origin: BlockPos) -> Space {
        if self.world {
            Space::WORLD
        } else if self.placement {
            Space::around(origin)
        } else if self.center {
            Space::centered(area)
        } else {
            Space::filling(area)
        }
    }
}

pub const COMMAND: Command = Command::with(&["/deform"], "souledit.region.deform", |given, call| {
    let region = call.region()?;
    let input = Input::read(given)?;
    if [input.world, input.placement, input.center].map(u8::from).iter().sum::<u8>() > 1 {
        return Err(Message::new("region.deform.one-origin").into());
    }
    let area = call.session.with(|session| session.selections.shape(&region.world))?;
    let (area, low) = (area.bounds(), region.shape.bounds().min());
    let origin = if input.placement {
        call.placement(&region.world)?
    } else {
        low
    };
    let context = call.context()?;
    let space = input.space(&area, origin);
    let formula = Formula::parse(&input.expression, space, &[], context);
    let heights = call.host.heights(&region.world);
    let heights =
        heights.ok_or_else(|| Message::new("common.edit.world-gone").arg(region.world.clone()))?;
    let deform = Deform {
        shape: Arc::clone(&region.shape),
        formula: formula.map_err(|error| fault(error).what)?,
        world: BlockBox::new(
            BlockPos::new(-WORLD_EDGE, *heights.start(), -WORLD_EDGE),
            BlockPos::new(WORLD_EDGE - 1, *heights.end(), WORLD_EDGE - 1),
        ),
        air: air(&context.states)?,
    };
    if !input.clipboard {
        return call.edit(region, deform.into_operation());
    }
    let held = held(call)?;
    let origin = held.clipboard.origin();
    let space = input.space(&held.bounds_at(origin), origin);
    let operation = deform.from_clipboard(&held, space, &context.states);
    call.may_wait(call.sender)?;
    let mut edit = call.new_edit(region, operation);
    let (outside, is_recorded) = (edit.outside, edit.recording.is_some());
    edit.tell = Some(Tell::new(move |summary| {
        finished(&held, summary, outside, is_recorded)
    }));
    Ok(Outcome::Edit(edit))
})
.text("region.deform")
.takes(Input::PARAMS);
