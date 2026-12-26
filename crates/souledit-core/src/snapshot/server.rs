//! The backups that the server makes, read through its own functions, for a build that does not see
//! their folder.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use super::SnapshotError;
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
    /// Opens one that the server hands out; `None` if it does not hold the world.
    pub(super) fn open(&self, name: &str) -> Result<Option<Opened>, SnapshotError> {
        let Self::Readable(server) = self else {
            return Err(SnapshotError::Unknown(name.to_owned()));
        };
        let opened = server.open(name).map_err(|error| error.of(name))?;
        Ok(opened.map(Opened::new))
    }
}

/// The backups of the server, for one world.
pub trait Backups: fmt::Debug + Send + Sync {
    /// Those it has now. Reads the disk, so only in the background.
    fn list(&self) -> Result<Vec<Backup>, BackupError>;

    /// Those it had a moment ago. Never waits.
    fn known(&self) -> Vec<Backup>;

    /// Opens one by its name until the answer is dropped; `None` if it does not hold the world.
    /// Only in the background.
    fn open(&self, name: &str) -> Result<Option<Box<dyn OpenBackup>>, BackupError>;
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
    /// Something else, in the words of the server.
    Failed(String),
}

impl BackupError {
    /// What it means for the snapshot with this name.
    pub(super) fn of(self, name: &str) -> SnapshotError {
        match self {
            Self::Gone => SnapshotError::Unknown(name.to_owned()),
            Self::Busy => SnapshotError::Busy,
            Self::Failed(why) => SnapshotError::Io(std::io::Error::other(why)),
        }
    }
}

impl fmt::Display for BackupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("the backup or the world is not there any more"),
            Self::Busy => f.write_str("too many backups are open"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

/// An open one, and what the server has said last when it could not read a chunk.
#[derive(Debug)]
pub struct Opened {
    backup: Box<dyn OpenBackup>,
    said: Mutex<Option<String>>,
}

impl Opened {
    pub fn new(backup: Box<dyn OpenBackup>) -> Self {
        Self {
            backup,
            said: Mutex::default(),
        }
    }

    /// Reads with `read` and keeps what is said if it fails.
    pub fn read<T>(
        &self,
        read: impl FnOnce(&dyn OpenBackup) -> Result<T, BackupError>,
    ) -> Option<T> {
        read(&*self.backup)
            .map_err(|error| {
                let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
                *said = Some(error.to_string());
            })
            .ok()
    }

    pub fn said(&self) -> Option<String> {
        let said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        said.clone()
    }
}
