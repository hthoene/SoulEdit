//! What `/ascend` and `/descend` share.

use std::ops::RangeInclusive;

use souledit_core::common::pos::BlockPos;
use soulkit::arguments;
use soulkit::command::Or;
use soulkit::command::kind::Whole;
use soulkit::message::Message;

use super::TALLEST;
use super::room::Room;
use crate::{Answer, Call, Move, Outcome, SoulEdit};

arguments! {
    pub(super) struct Levels for SoulEdit {
        levels: i32 = Or(Whole(1, TALLEST), "1"),
    }
}

/// Goes by so many floors, or as many as there are. `heights` answers where the feet may be, the
/// nearest first, from where they are now and from the lowest and highest block of the world.
/// `done` is told with the number of floors, `none` if there is none.
pub fn go<H: Iterator<Item = i32>>(
    call: &Call<'_>,
    Levels { levels }: Levels,
    heights: impl FnOnce(i32, &RangeInclusive<i32>) -> H,
    done: Message,
    none: Message,
) -> Answer {
    let (room, from) = Room::here(call)?;
    let places = heights(from.y, &room.heights).map(|y| BlockPos { y, ..from });
    let floors = places.filter(|&at| room.has_ground(at) && room.is_free(at));
    let Some((passed, to)) = (1..=levels).zip(floors).last() else {
        return Err(none.into());
    };
    Ok(Outcome::Move(Move {
        told: Some(done.arg(passed)),
        ..Move::to(room.world, to)
    }))
}
