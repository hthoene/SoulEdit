//! What the types of arguments may ask about whoever typed the command.

use std::sync::Arc;

use souledit_core::common::biome::BiomeTable;
use souledit_core::common::context::Context;
use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::StateTable;

/// The sender of a command.
pub trait Caller {
    /// The block a player's feet are in; `None` for senders without a body.
    fn position(&self) -> Option<BlockPos>;

    /// Where a player looks; `None` for senders without a body.
    fn view(&self) -> Option<View>;

    /// The loaded worlds.
    fn worlds(&self) -> Vec<WorldName>;

    /// What patterns and masks refer to: the same for all of one command. `None` until the server
    /// has told us its blocks.
    fn context(&self) -> Option<&Context>;
}

/// A sender for whom texts refer to something else.
pub struct InContext<'a> {
    /// The sender.
    pub caller: &'a dyn Caller,
    /// What patterns and masks refer to.
    pub context: Context,
}

impl Caller for InContext<'_> {
    fn position(&self) -> Option<BlockPos> {
        self.caller.position()
    }

    fn view(&self) -> Option<View> {
        self.caller.view()
    }

    fn worlds(&self) -> Vec<WorldName> {
        self.caller.worlds()
    }

    fn context(&self) -> Option<&Context> {
        Some(&self.context)
    }
}

impl std::fmt::Debug for InContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let context = &self.context;
        f.debug_struct("InContext")
            .field("context", context)
            .finish_non_exhaustive()
    }
}

/// What the server knows by name.
#[derive(Clone, Debug)]
pub struct Tables {
    /// The block states.
    pub states: Arc<StateTable>,
    /// The biomes.
    pub biomes: Arc<BiomeTable>,
    /// The ids of all kinds of entities.
    pub entity_types: Arc<[Box<str>]>,
}

/// Where a player looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Degrees around the vertical axis: 0 south, 90 west.
    pub yaw: f32,
    /// Degrees from the horizon: -90 up, 90 down.
    pub pitch: f32,
}

impl View {
    /// The direction as a vector of length 1.
    pub fn vector(self) -> [f64; 3] {
        let (yaw, pitch) = (
            f64::from(self.yaw).to_radians(),
            f64::from(self.pitch).to_radians(),
        );
        [
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        ]
    }
}

/// The names of a world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldName {
    /// The id of its dimension, such as `minecraft:overworld`.
    pub id: String,
    /// The name of its folder.
    pub folder: String,
}
