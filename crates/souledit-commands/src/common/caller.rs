//! What the types of arguments may ask about whoever typed the command.

use souledit_core::common::pos::BlockPos;

/// The sender of a command.
pub trait Caller {
    /// The block a player's feet are in; `None` for senders without a body.
    fn position(&self) -> Option<BlockPos>;

    /// Where a player looks; `None` for senders without a body.
    fn view(&self) -> Option<View>;

    /// The loaded worlds.
    fn worlds(&self) -> Vec<WorldName>;
}

/// Where a player looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Degrees around the vertical axis: 0 south, 90 west.
    pub yaw: f32,
    /// Degrees from the horizon: -90 up, 90 down.
    pub pitch: f32,
}

/// The names of a world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldName {
    /// The id of its dimension, such as `minecraft:overworld`.
    pub id: String,
    /// The name of its folder.
    pub folder: String,
}
