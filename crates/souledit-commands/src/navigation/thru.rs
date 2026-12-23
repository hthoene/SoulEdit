//! `/thru`: goes through the wall in front of the player.

use souledit_core::common::pos::BlockPos;
use soulkit::message::Message;

use super::room::Room;
use crate::{Answer, Call, Command, Outcome};

/// So far below the player's feet the ground behind the wall may be.
const DOWN: i32 = 2;

pub const COMMAND: Command =
    Command::with(&["thru"], "souledit.navigation.thru", |_, call| pass(call))
        .text("navigation.thru")
        .player();

/// The columns in front of a block at its height, one after another through their sides, for a
/// view with this yaw in degrees. The block itself is not among them.
fn ahead(from: BlockPos, yaw: f32) -> impl Iterator<Item = BlockPos> {
    let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
    let along = [-sin, cos];
    // The view starts in the middle of the block.
    let between = along.map(|along| 1.0 / along.abs());
    let mut side = between.map(|between| between / 2.0);
    let mut at = from;
    std::iter::repeat_with(move || {
        let axis = usize::from(side[1] < side[0]);
        side[axis] += between[axis];
        let step = if along[axis] < 0.0 { -1 } else { 1 };
        at = at.offset(if axis == 0 { [step, 0, 0] } else { [0, 0, step] });
        at
    })
}

/// Goes to the first free place behind the wall in view.
pub fn pass(call: &Call<'_>) -> Answer {
    let (Some(from), Some(view)) = (call.host.position(), call.host.view()) else {
        return Err(Message::new("common.players-only").into());
    };
    let room = Room::of(call)?;
    let most = call.settings.navigation.max_wall as usize;
    let mut columns = ahead(from, view.yaw).peekable();
    let mut before = 0;
    while columns.next_if(|&at| room.is_free(at)).is_some() {
        before += 1;
        if before >= most {
            return Err(Message::new("navigation.thru.no-wall").into());
        }
    }
    // The wall and the first place behind it.
    let mut behind = columns.take(most + 1);
    let to = behind.find(|&at| room.is_free(at));
    let to = to.ok_or_else(|| Message::new("navigation.thru.too-thick").arg(most))?;
    let below = (0..=DOWN).map(|down| to.offset([0, -down, 0]));
    let mut reachable = below.take_while(|&at| room.is_free(at));
    let ground = reachable.find(|&at| room.has_ground(at));
    Ok(Outcome::Move {
        world: room.world,
        to: ground.unwrap_or(to),
    })
}
