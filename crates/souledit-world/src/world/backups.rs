//! The backups of the server, out of which it reads chunks for us. The only place that asks for
//! them, and only the WASM build does: native reads their folder.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use souledit_core::common::pos::ChunkPos;
use souledit_core::snapshot::{Backup, BackupError, Backups, OpenBackup};
use soulkit_server::sdk::{self, Error, ErrorCode, scheduler};

/// How long a list is new enough for suggestions.
const FRESH: Duration = Duration::from_secs(5);

/// A chunk where no world has any. To ask for it tells whether a backup holds the world, and the
/// server unpacks nothing for that.
const NOWHERE: ChunkPos = ChunkPos::new(i32::MAX, i32::MAX);

/// The backups of the server. Clones share them.
#[derive(Clone, Debug, Default)]
pub struct Archive(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    known: Mutex<Known>,
    /// The server allows only a few open ones, so all who read out of the same one share it.
    open: Mutex<HashMap<String, Weak<Open>>>,
}

/// The last list.
#[derive(Debug, Default)]
struct Known {
    all: Vec<Backup>,
    since: Option<Instant>,
    is_asking: bool,
}

/// An open backup.
#[derive(Debug)]
struct Open {
    name: String,
    /// The server closes one that nobody has read for a while.
    backup: Mutex<Arc<sdk::backups::OpenBackup>>,
}

/// Those of one world.
#[derive(Debug)]
struct OfWorld {
    archive: Archive,
    world: String,
}

/// An open one, for one world.
#[derive(Debug)]
struct Reading {
    open: Arc<Open>,
    world: String,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What an answer of the server means for us. No other place looks at the codes of an open backup.
fn reason(error: &Error) -> BackupError {
    match error.code() {
        ErrorCode::NotFound => BackupError::Gone,
        ErrorCode::Limit => BackupError::Busy,
        _ => BackupError::Failed(error.to_string()),
    }
}

impl Archive {
    /// Those that hold the world with this id.
    pub fn of(&self, world: String) -> Arc<dyn Backups> {
        Arc::new(OfWorld {
            archive: self.clone(),
            world,
        })
    }

    fn list(&self) -> Result<Vec<Backup>, BackupError> {
        let all = match sdk::backups::list() {
            Ok(all) => all,
            // `commands.blocked` of the server keeps them from everybody.
            Err(error) if error.code() == ErrorCode::Denied => Vec::new(),
            Err(error) => return Err(reason(&error)),
        };
        let all: Vec<_> = all
            .into_iter()
            .map(|backup| Backup {
                name: backup.id,
                seconds: backup.created,
            })
            .collect();
        let mut known = lock(&self.0.known);
        known.all.clone_from(&all);
        known.since = Some(Instant::now());
        Ok(all)
    }

    fn open(&self, name: &str) -> Result<Arc<Open>, BackupError> {
        let mut all = lock(&self.0.open);
        all.retain(|_, open| open.strong_count() > 0);
        if let Some(open) = all.get(name).and_then(Weak::upgrade) {
            return Ok(open);
        }
        let backup = sdk::backups::open(name).map_err(|error| reason(&error))?;
        let open = Arc::new(Open {
            name: name.to_owned(),
            backup: Mutex::new(Arc::new(backup)),
        });
        all.insert(name.to_owned(), Arc::downgrade(&open));
        Ok(open)
    }
}

impl Backups for OfWorld {
    fn list(&self) -> Result<Vec<Backup>, BackupError> {
        self.archive.list()
    }

    fn known(&self) -> Vec<Backup> {
        let mut known = lock(&self.archive.0.known);
        let is_fresh = known.since.is_some_and(|since| since.elapsed() < FRESH);
        if !is_fresh && !known.is_asking {
            let archive = self.archive.clone();
            let asked = scheduler::run_async(move || {
                // Whoever types the command hears why there are none.
                let _ = archive.list();
                lock(&archive.0.known).is_asking = false;
            });
            known.is_asking = asked.is_ok();
        }
        known.all.clone()
    }

    fn open(&self, name: &str) -> Result<Option<Box<dyn OpenBackup>>, BackupError> {
        let reading = Reading {
            open: self.archive.open(name)?,
            world: self.world.clone(),
        };
        let backup = Arc::clone(&lock(&reading.open.backup));
        let asked = backup.chunk_nbt(&reading.world, NOWHERE.x, NOWHERE.z);
        match asked.map_err(|error| reason(&error)) {
            Ok(_) => Ok(Some(Box::new(reading))),
            Err(BackupError::Gone) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl Reading {
    fn read<T>(
        &self,
        read: impl Fn(&sdk::backups::OpenBackup) -> sdk::Result<T>,
    ) -> Result<T, BackupError> {
        let backup = Arc::clone(&lock(&self.open.backup));
        match read(&backup).map_err(|error| reason(&error)) {
            Err(BackupError::Gone) => {}
            done => return done,
        }
        // The server has closed it meanwhile.
        let again = Arc::new(sdk::backups::open(&self.open.name).map_err(|error| reason(&error))?);
        *lock(&self.open.backup) = Arc::clone(&again);
        read(&again).map_err(|error| reason(&error))
    }
}

impl OpenBackup for Reading {
    fn chunk(&self, at: ChunkPos) -> Result<Option<Vec<u8>>, BackupError> {
        self.read(|backup| backup.chunk_nbt(&self.world, at.x, at.z))
    }

    fn entities(&self, at: ChunkPos) -> Result<Option<Vec<u8>>, BackupError> {
        self.read(|backup| backup.entities_nbt(&self.world, at.x, at.z))
    }
}
