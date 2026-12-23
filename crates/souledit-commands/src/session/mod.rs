//! What SoulEdit remembers about each player and the console.

mod selection;
mod store;

use serde::{Deserialize, Serialize};

use crate::Command;

pub use selection::{Selection, Selections, Which};
pub use store::{Sessions, Slot};

/// Who types commands and has a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sender {
    /// The console.
    Console,
    /// A player by UUID.
    Player(u128),
    /// A command block: its world as a number of this server run, and its place.
    Block(u64, [i32; 3]),
    /// Somebody a command block, a function or the console runs commands as.
    Entity(u128),
}

/// The state of one player or the console. A new part is a field here; what shall outlive the
/// server is saved by itself, the rest gets `#[serde(skip)]`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Session {
    /// Where commands build that build "where you are".
    pub placement: Placement,
    /// Whether `//fast` is on.
    #[serde(skip)]
    pub fast: bool,
    /// Whether neighbours of edited blocks react; `None` as the settings say.
    pub neighbors: Option<bool>,
    /// The change limit the player has set; `None` for that of the groups.
    pub change_limit: Option<u64>,
    /// The id of the world commands work in; `None` for the player's own.
    pub world: Option<String>,
    /// What is selected in each world.
    pub selections: Selections,
    /// The command that waits for `//confirm`.
    #[serde(skip)]
    pub waiting: Option<Waiting>,
}

/// Where commands build that build "where you are".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Placement {
    /// The point.
    pub anchor: Anchor,
    /// How far from it.
    pub offset: [i32; 3],
}

/// The point a placement counts from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    /// The block the player's feet are in.
    #[default]
    Player,
    /// The first position of the selection.
    Pos1,
    /// The lowest corner of the selection.
    Min,
    /// The highest corner of the selection.
    Max,
    /// The centre of the selection.
    Center,
    /// 0, 0, 0.
    World,
    /// The place where `/placement here` was typed.
    Here([i32; 3]),
}

/// A command that waits for `//confirm`.
#[derive(Clone, Debug)]
pub struct Waiting {
    /// The command.
    pub command: &'static Command,
    /// Its arguments.
    pub line: String,
    /// Until when it can be confirmed, on the clock of the server.
    pub until_ms: u64,
}
