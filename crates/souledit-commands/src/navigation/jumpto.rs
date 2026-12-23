//! `/jumpto`: goes to the block the player looks at.

use souledit_core::common::pos::BlockPos;
use soulkit::arguments;
use soulkit::command::kind::{Coordinates, OneWorld};
use soulkit::command::{Caller, Fault, Kind, Offers, Optional};
use soulkit::message::Message;

use super::room::Room;
use crate::{Answer, Call, Command, Outcome, SoulEdit};

/// Coordinates, with a world in front of them if it is not the player's own.
#[derive(Clone, Copy, Debug)]
struct Place;

impl Kind<SoulEdit> for Place {
    type Value = (Option<String>, BlockPos);

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<Self::Value, Fault> {
        let is_long = text.split(',').count() == 4;
        let Some((world, at)) = text.split_once(',').filter(|_| is_long) else {
            return Ok((None, Kind::parse(&Coordinates, text, caller)?));
        };
        let world = Kind::parse(&OneWorld, world, caller).map_err(|fault| {
            // Its place counts from the start of the text already.
            Fault::new(fault.at, fault.what)
        })?;
        let from = text.len() - at.len();
        let at = Kind::parse(&Coordinates, at, caller)
            .map_err(|fault| Fault::new(from + fault.at.start..from + fault.at.end, fault.what))?;
        Ok((Some(world), at))
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        Kind::suggest(&Coordinates, caller, offers);
    }

    fn explain(&self) -> Message {
        Message::new("navigation.jumpto.place")
    }
}

arguments! {
    struct Input for SoulEdit {
        place: Option<(Option<String>, BlockPos)> = Optional(Place),
    }
}

pub const COMMAND: Command = Command::with(
    &["jumpto", "j"],
    "souledit.navigation.jumpto",
    |given, call| {
        let Some((world, to)) = Input::read(given)?.place else {
            return jump(call, call.settings.trace.max_range);
        };
        let world = world.or_else(|| call.host.world());
        let world = world.ok_or_else(|| Message::new("common.players-only"))?;
        Ok(Outcome::Move { world, to })
    },
)
.text("navigation.jumpto")
.takes(Input::PARAMS)
.player();

/// Goes to the first free place at or above the block in view.
pub fn jump(call: &Call<'_>, range: u32) -> Answer {
    let at = call.sight(range)?.at;
    let room = Room::of(call)?;
    // Right above the highest block is still room.
    let mut places = (at.y..=*room.heights.end() + 1).map(|y| BlockPos { y, ..at });
    let to = places.find(|&at| room.is_free(at));
    let to = to.ok_or_else(|| Message::new("navigation.jumpto.no-room"))?;
    Ok(Outcome::Move {
        world: room.world,
        to,
    })
}
