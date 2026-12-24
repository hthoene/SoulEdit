//! The history of edits on disk: what `//undo` and `//redo` bring back.
//!
//! Each edit is a file that only grows: the old and new content of every changed position, written
//! before the world changes. The engine hands it to an [`EditRecorder`]. To take an edit back or
//! repeat it, [`History::replay`] makes an operation and a recorder from its file, which run as an
//! edit like any other. Neither way holds more than a few chunks in memory.
//!
//! [`OldContent`] reads what an edit has replaced for any other purpose, such as a backup. The
//! [`Ledger`] lists the edits of all sessions; [`Rollback`] takes back what somebody has changed in
//! an area, and [`Inspection`] tells who has changed a block.
//!
//! **Nothing is lost or doubled:** whatever an undo or redo replaces is what the opposite brings
//! back. Where something else changed the world after the edit, the present content is added to the
//! file first, in place of what the edit had left there.
//!
//! Functions that touch files say so; they belong into the background.

mod content;
mod file;
mod frame;
mod inspection;
mod ledger;
mod list;
mod old;
mod paid;
mod question;
mod reading;
mod recorder;
mod replay;
mod rolled_back;
#[cfg(test)]
mod tests;

pub use crate::common::storage::{Folder, Storage, StoredFile};
pub use inspection::{Inspection, Page, Touch};
pub use ledger::{Histories, Ledger};
pub use list::{Entry, History, WeakHistory};
pub use old::OldContent;
pub use paid::{Gains, Paid, Payer, Settlement};
pub use recorder::EditRecorder;
pub use replay::Replay;
pub use rolled_back::{Found, Rollback, Whose};

use std::fmt;
use std::io;
use std::sync::Arc;

use crate::common::biome::BiomeTable;
use crate::common::pos::BlockBox;
use crate::common::state::StateTable;
use crate::common::tables;
use crate::upgrade::Upgrade;

/// The names of this run of the server. Files hold names, never the server's numbers.
#[derive(Clone, Debug)]
pub struct Tables {
    /// All block states.
    pub states: Arc<StateTable>,
    /// All biomes.
    pub biomes: Arc<BiomeTable>,
    /// Who upgrades what older versions of the game have written; without anybody it is taken as it
    /// is.
    pub upgrade: Option<Arc<dyn Upgrade>>,
}

impl From<tables::Tables> for Tables {
    fn from(all: tables::Tables) -> Self {
        Self {
            states: all.states,
            biomes: all.biomes,
            upgrade: None,
        }
    }
}

/// What the history keeps about an edit besides its blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditInfo {
    /// Its unique id.
    pub id: u128,
    /// Who made it.
    pub player: u128,
    /// When, in milliseconds since 1970.
    pub time_ms: u64,
    /// The seed of its random choices.
    pub seed: u64,
    /// The blocks it was about.
    pub bounds: BlockBox,
    /// The id of the world.
    pub world: String,
    /// The command as typed.
    pub command: String,
}

/// How much history is kept. `u64::MAX` stands for no limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeepLimits {
    /// Older edits are deleted.
    pub age_ms: u64,
    /// The oldest edits are deleted until all files together are not larger. An edit that is
    /// larger on its own ends there.
    pub bytes: u64,
    /// Of more edits than these the oldest are deleted; the last one always stays.
    pub edits: u64,
}

/// The two ways through the history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Takes an edit back.
    Undo,
    /// Repeats an edit that was taken back.
    Redo,
}

/// Why history could not be read.
#[derive(Debug)]
pub enum HistoryError {
    /// The disk failed.
    Io(io::Error),
    /// The file is not as it was written. Nothing of it is used.
    Damaged,
    /// Another version of the plugin has written it.
    OtherFormat,
    /// The server does not know this block state or biome, for example after an update.
    UnknownName(String),
}

impl From<io::Error> for HistoryError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl fmt::Display for HistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "the history could not be read: {error}"),
            Self::Damaged => f.write_str("the history of this edit is damaged"),
            Self::OtherFormat => f.write_str("another version of the plugin wrote this history"),
            Self::UnknownName(name) => write!(f, "the server does not know {name}"),
        }
    }
}

impl std::error::Error for HistoryError {}
