//! Backups of worlds, called snapshots by those who type the commands: finding them in a folder,
//! reading chunks out of them, and the operation that puts a part of a world back.
//!
//! Nothing here writes to a backup. Region files that lie packed in an archive are unpacked into a
//! folder of their own first, only those that are needed.

mod anvil;
mod archive;
mod chunk;
mod find;
mod numbered;
mod opening;
mod own;
mod places;
mod region;
mod restore;
mod server;
mod source;
#[cfg(test)]
mod tests;
mod zone;

use std::fmt;
use std::io::{self, ErrorKind};

pub(crate) use anvil::upgraded_blocks;
pub use chunk::ChunkError;
pub use find::{Choice, Finder, Found, Search, Snapshot, stamp};
pub use opening::Unpacked;
pub use places::Places;
pub use restore::{Findings, Report, RestoreOrder, Restoring, restore};
pub use server::{Backup, BackupError, Backups, OpenBackup, ServerBackups};
pub use zone::Zone;

/// The most bytes of a chunk or a list of names, unpacked. The game's own chunks stay far below.
const MOST_RECORD: usize = 128 << 20;

/// Why a snapshot cannot be used.
#[derive(Debug)]
pub enum SnapshotError {
    /// The disk or the system.
    Io(io::Error),
    /// There is no folder with snapshots.
    NoFolder,
    /// None holds the world.
    NoneOfWorld,
    /// There is none of this name.
    Unknown(String),
    /// This one does not hold the world.
    WithoutWorld(String),
    /// The archive is damaged or cut off.
    Damaged(String),
    /// The archive is packed in a way that nobody here knows.
    Unread(String),
    /// The server lets nobody open another of its own for now.
    Busy,
    /// The world is not loaded, so the server reads nothing for it.
    Unloaded,
    /// Unpacked it takes more room on the disk than allowed, in bytes.
    TooLarge {
        /// The limit.
        most: u64,
    },
}

impl SnapshotError {
    /// What went wrong while reading an archive with this name.
    fn reading(name: &str, error: io::Error) -> Self {
        match error.kind() {
            // Unpackers say "other" for what they cannot make sense of.
            ErrorKind::InvalidData
            | ErrorKind::InvalidInput
            | ErrorKind::UnexpectedEof
            | ErrorKind::Other => Self::Damaged(name.to_owned()),
            ErrorKind::Unsupported => Self::Unread(name.to_owned()),
            _ => Self::Io(error),
        }
    }
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::NoFolder => f.write_str("there is no folder with snapshots"),
            Self::NoneOfWorld => f.write_str("no snapshot holds the world"),
            Self::Unknown(name) => write!(f, "there is no snapshot {name}"),
            Self::WithoutWorld(name) => write!(f, "{name} does not hold the world"),
            Self::Damaged(name) => write!(f, "{name} is damaged"),
            Self::Unread(name) => write!(f, "{name} is packed in an unknown way"),
            Self::Busy => f.write_str("too many backups of the server are open"),
            Self::Unloaded => f.write_str("the world is not loaded"),
            Self::TooLarge { most } => write!(f, "more than {most} bytes to unpack"),
        }
    }
}

impl std::error::Error for SnapshotError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

/// An error for what contradicts its format.
fn damaged() -> io::Error {
    ErrorKind::InvalidData.into()
}
