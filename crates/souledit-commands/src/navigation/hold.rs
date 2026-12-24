//! Keeping a player in the air, on glass or by flight.

use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::state::Fact;
use souledit_core::engine::Urgency;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Single;

use super::room::Room;
use crate::settings::Hold;
use crate::{Answer, Call, Move, NewEdit, Outcome};

/// What the flags `-f` and `-g` ask for; without one, what the settings say. Glass goes first, and
/// it is also for those who may not fly.
pub fn chosen(call: &Call<'_>, flight: bool, glass: bool) -> Hold {
    let wanted = if glass {
        Hold::Glass
    } else if flight {
        Hold::Flight
    } else {
        call.settings.navigation.hold
    };
    if wanted == Hold::Flight && !call.host.may_fly() {
        Hold::Glass
    } else {
        wanted
    }
}

/// Goes to a place and keeps the player there, unless they can stand there anyway.
pub fn go(call: &Call<'_>, room: Room<'_>, to: BlockPos, hold: Hold) -> Answer {
    let has_ground = room.has_ground(to);
    let there = Move::to(room.world.clone(), to);
    if has_ground {
        return Ok(Outcome::Move(there));
    }
    if hold == Hold::Flight {
        return Ok(Outcome::Move(Move {
            flies: true,
            ..there
        }));
    }
    let context = call.context()?;
    let below = to.offset([0, -1, 0]);
    let is_air = |state| context.states.with_fact(Fact::Air).contains(state);
    let glass = context.states.parse("glass").ok();
    let (Some(glass), true) = (glass, call.host.state(below).is_some_and(is_air)) else {
        return Ok(Outcome::Move(there));
    };
    call.may_wait(call.sender)?;
    let region = call.inside(room.world, Arc::new(BlockBox::new(below, below)))?;
    let fill = Fill {
        shape: Arc::clone(&region.shape),
        mask: None,
        pattern: Box::new(Single(glass)),
        shared: Arc::clone(&context.shared),
    };
    Ok(Outcome::Edit(NewEdit {
        // Whoever goes there before the glass does falls through it.
        then: Some(there),
        urgency: Urgency::Interactive,
        is_quiet: true,
        ..call.unmasked_edit(region, Operation::Block(Box::new(fill)))
    }))
}
