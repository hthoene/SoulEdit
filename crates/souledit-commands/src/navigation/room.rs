//! Where a player has room.

use std::ops::RangeInclusive;

use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::{Fact, StateSet};
use soulkit::message::Message;

use crate::blocks::{FIRE, states_of};
use crate::{Call, Host};

/// Finds free places in the player's world.
pub struct Room<'a> {
    host: &'a dyn Host,
    /// The id of the world.
    pub world: String,
    /// Its lowest and highest block.
    pub heights: RangeInclusive<i32>,
    solid: &'a StateSet,
    /// Neither a player stands in it nor in what is in its way.
    closed: StateSet,
}

impl<'a> Room<'a> {
    /// The world the player is in.
    pub fn of(call: &'a Call<'_>) -> Result<Self, Message> {
        let states = &call.context()?.states;
        let world = call.host.world();
        let world = world.ok_or_else(|| Message::new("common.players-only"))?;
        let heights = call.host.heights(&world);
        let gone = || Message::new("common.edit.world-gone").arg(world.clone());
        let heights = heights.ok_or_else(gone)?;
        let solid = states.with_fact(Fact::Solid);
        let mut closed = states_of(states, &["lava"]);
        closed.unite(&states_of(states, &FIRE));
        closed.unite(solid);
        Ok(Self {
            host: call.host,
            world,
            heights,
            solid,
            closed,
        })
    }

    /// The world the player is in, and the block of their feet.
    pub fn here(call: &'a Call<'_>) -> Result<(Self, BlockPos), Message> {
        let from = call.host.position();
        let from = from.ok_or_else(|| Message::new("common.players-only"))?;
        Ok((Self::of(call)?, from))
    }

    /// Whether nothing in this block stops or burns a player.
    pub fn is_open(&self, at: BlockPos) -> bool {
        // Above the world there is only air.
        at.y > *self.heights.end()
            || self
                .host
                .state(at)
                .is_some_and(|state| !self.closed.contains(state))
    }

    /// Whether a player with the feet in this block has room: two blocks without anything that
    /// stops them or burns.
    pub fn is_free(&self, at: BlockPos) -> bool {
        self.is_open(at) && self.is_open(at.offset([0, 1, 0]))
    }

    /// The first place with room at this block or above it.
    pub fn first_free(&self, from: BlockPos) -> Option<BlockPos> {
        // Right above the highest block is still room.
        let mut places = (from.y..=*self.heights.end() + 1).map(|y| BlockPos { y, ..from });
        places.find(|&at| self.is_free(at))
    }

    /// Whether something solid is right below.
    pub fn has_ground(&self, at: BlockPos) -> bool {
        let below = self.host.state(at.offset([0, -1, 0]));
        below.is_some_and(|below| self.solid.contains(below))
    }
}
