//! `//drain`: removes the water and lava around.

use std::sync::Arc;

use souledit_core::common::shape::Ellipsoid;
use souledit_core::common::state::{Direction, StateId, StateSet, StateTable};
use souledit_core::mask::MaskPlan;
use souledit_core::op::Steps;
use souledit_core::pattern::Change;
use soulkit::arguments;
use soulkit::command::{Required, Switch};
use soulkit::command::kind::SIZE;

use super::connected::{Connected, WATER, around};
use super::nearby::Place;
use crate::blocks::states_of;
use crate::clipboard::air;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Required(SIZE),
        waterlogged: bool = Switch('w'),
    }
}

/// A waterlogged block without its water; `None` for others.
fn dry(table: &StateTable, state: StateId) -> Option<StateId> {
    let block = table.block_of(state)?;
    let property = block.property("waterlogged")?;
    let is_wet = block.value(state, property) == Some("true");
    is_wet.then(|| block.with(state, property, "false"))?
}

pub const COMMAND: Command = Command::with(&["/drain"], "souledit.utility.drain", |given, call| {
    let input = Input::read(given)?;
    let place = Place::of(call)?;
    call.check_radius(input.radius)?;
    let table = &place.context.states;
    let air = air(table)?;
    let mut fluids = states_of(table, &WATER);
    fluids.unite(&states_of(table, &["lava"]));
    let mut through = fluids.clone();
    if input.waterlogged {
        let wet: StateSet = table
            .states()
            .filter(|&state| dry(table, state).is_some())
            .collect();
        through.unite(&wet);
    }
    let states = Arc::clone(table);
    let pattern = Change::new(Arc::clone(table), move |state| {
        if fluids.contains(state) {
            Some(air)
        } else {
            dry(&states, state)
        }
    });
    Connected {
        start: Arc::new(around(&place)),
        within: Arc::new(Ellipsoid::new(place.at, [input.radius; 3])),
        through: MaskPlan::states(through),
        steps: Steps::Sides(&Direction::ALL),
        further: None,
        mask: None,
        pattern: Box::new(pattern),
        nothing: "utility.drain.nothing",
    }
    .edit(&place)
})
.text("utility.drain")
.takes(Input::PARAMS);
