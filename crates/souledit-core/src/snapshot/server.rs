//! The backups that the server makes, read through its own functions, for a build that does not see
//! their folder.

use std::fmt;
use std::sync::Arc;

use super::{ChunkError, SnapshotError};
use crate::common::pos::ChunkPos;

/// How the backups of the server are reached.
#[derive(Clone, Debug, Default)]
pub enum ServerBackups {
    /// They lie in the folder with all others.
    #[default]
    InFolder,
    /// The server would hand them out, but an operator has to allow it first.
    NotGranted,
    /// The server hands them out.
    Readable(Arc<dyn Backups>),
}

impl ServerBackups {
    /// Opens one that the server hands out.
    pub(super) fn open(&self, name: &str) -> Result<Box<dyn OpenBackup>, SnapshotError> {
        let Self::Readable(server) = self else {
            return Err(SnapshotError::Unknown(name.to_owned()));
        };
        server.open(name).map_err(|error| error.of(name))
    }
}

/// The backups of the server, for one world.
pub trait Backups: fmt::Debug + Send + Sync {
    /// Those it has now. Reads the disk, so only in the background.
    fn list(&self) -> Result<Vec<Backup>, BackupError>;

    /// Those it had a moment ago. Never waits.
    fn known(&self) -> Vec<Backup>;

    /// Opens one by its name until the answer is dropped. Only in the background.
    fn open(&self, name: &str) -> Result<Box<dyn OpenBackup>, BackupError>;
}

/// A backup of the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    /// Its name, that of its file.
    pub name: String,
    /// When it was made, in seconds since 1970.
    pub seconds: u64,
}

/// One whose chunks can be read, in the background. Those of a region should come one after another.
pub trait OpenBackup: fmt::Debug + Send + Sync {
    /// A chunk in the form of the game and of the version of the server; `None` if there was none.
    fn chunk(&self, at: ChunkPos) -> Result<Option<Vec<u8>>, BackupError>;

    /// The same for the entities of a chunk.
    fn entities(&self, at: ChunkPos) -> Result<Option<Vec<u8>>, BackupError>;
}

/// Why the server gives nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupError {
    /// It is not there any more.
    Gone,
    /// As many are open as the server allows.
    Busy,
    /// It does not hold the world.
    WithoutWorld,
    /// The world is not loaded, and the server only reads for those that are.
    Unloaded,
    /// The chunk is from before Minecraft 1.20, and the server is set not to upgrade such.
    TooOld,
    /// The server has too little room on its disk to unpack the chunk.
    NoSpace,
    /// Something else, in the words of the server.
    Failed(String),
}

impl BackupError {
    /// What it means for the snapshot with this name.
    pub(super) fn of(self, name: &str) -> SnapshotError {
        match self {
            Self::Gone => SnapshotError::Unknown(name.to_owned()),
            Self::Busy => SnapshotError::Busy,
            Self::WithoutWorld => SnapshotError::WithoutWorld(name.to_owned()),
            Self::Unloaded => SnapshotError::Unloaded,
            // Only a chunk can be too old or have no room.
            Self::TooOld | Self::NoSpace | Self::Failed(_) => {
                SnapshotError::Io(std::io::Error::other(self.to_string()))
            }
        }
    }

    /// Why a chunk stays as it is because of it.
    pub(super) const fn of_chunk(&self) -> ChunkError {
        match self {
            Self::Gone => ChunkError::Gone,
            Self::Busy => ChunkError::Busy,
            Self::WithoutWorld => ChunkError::Missing,
            Self::Unloaded => ChunkError::Unloaded,
            Self::TooOld => ChunkError::TooOld,
            Self::NoSpace => ChunkError::NoSpace,
            Self::Failed(_) => ChunkError::Refused,
        }
    }
}

impl fmt::Display for BackupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("the backup is not there any more"),
            Self::Busy => f.write_str("too many backups are open"),
            Self::WithoutWorld => f.write_str("the backup does not hold the world"),
            Self::Unloaded => f.write_str("the world is not loaded"),
            Self::TooOld => f.write_str("the server does not upgrade chunks this old"),
            Self::NoSpace => f.write_str("the server has too little free disk space"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}
