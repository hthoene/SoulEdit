//! A disk in memory that fills up, or stops in the middle of whatever is done.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::common::testing::Rng;
use crate::history::{Storage, StoredFile};

/// A folder in memory. Copies show the same one.
#[derive(Clone, Debug)]
pub struct SimDisk(Arc<Mutex<State>>);

/// An open file of a [`SimDisk`].
#[derive(Debug)]
pub struct SimFile(Arc<Mutex<State>>, String);

#[derive(Debug)]
struct State {
    files: BTreeMap<String, Content>,
    /// How many bytes fit in.
    room: usize,
    /// How many more changes it takes before it stops.
    steps_left: u64,
    steps: u64,
    rng: Rng,
}

#[derive(Clone, Debug, Default)]
struct Content {
    bytes: Vec<u8>,
    /// What a power failure leaves at least.
    synced: Vec<u8>,
    /// Whether a power failure leaves the name.
    is_listed: bool,
}

impl Default for SimDisk {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State {
            files: BTreeMap::new(),
            room: usize::MAX,
            steps_left: u64::MAX,
            steps: 0,
            rng: Rng::new(0),
        })))
    }
}

impl State {
    /// Counts a change. Answers whether it is the one in which the disk stops.
    fn step(&mut self) -> io::Result<bool> {
        self.steps += 1;
        if self.steps_left == 0 {
            return Err(ErrorKind::NotConnected.into());
        }
        self.steps_left -= 1;
        Ok(self.steps_left == 0)
    }

    /// A change that happens as a whole or not at all.
    fn whole_step(&mut self) -> io::Result<()> {
        if self.step()? && self.rng.below(2) == 0 {
            return Err(ErrorKind::NotConnected.into());
        }
        Ok(())
    }

    fn file(&mut self, name: &str) -> io::Result<&mut Content> {
        self.files
            .get_mut(name)
            .ok_or_else(|| ErrorKind::NotFound.into())
    }

    fn used(&self) -> usize {
        self.files.values().map(|file| file.bytes.len()).sum()
    }
}

impl SimDisk {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many changes were made.
    pub fn steps(&self) -> u64 {
        self.state().steps
    }

    /// Lets the disk stop in the middle of a change after so many whole ones. `seed` decides how
    /// much of it is done.
    pub fn stop_after(&self, steps: u64, seed: u64) {
        let mut state = self.state();
        state.steps_left = steps + 1;
        state.rng = Rng::new(seed);
    }

    /// Lets only so many bytes fit in.
    pub fn set_room(&self, bytes: usize) {
        self.state().room = bytes;
    }

    /// The disk after a new start of the server, or of the whole machine. The latter loses some of
    /// what was not synced.
    #[must_use]
    pub fn restarted(&self, power_failed: bool) -> Self {
        let mut state = self.state();
        let State { files, rng, .. } = &mut *state;
        let mut files = files.clone();
        if power_failed {
            files.retain(|_, file| file.is_listed || rng.below(2) == 0);
            for file in files.values_mut() {
                let new = file.bytes.strip_prefix(&file.synced[..]);
                let lost = u32::try_from(new.map_or(0, <[u8]>::len)).unwrap_or(u32::MAX);
                if new.is_none() || rng.below(3) == 0 {
                    file.bytes.clone_from(&file.synced);
                } else {
                    let left = file.bytes.len() - rng.below(lost + 1) as usize;
                    file.bytes.truncate(left);
                }
            }
        }
        for file in files.values_mut() {
            file.synced.clone_from(&file.bytes);
            file.is_listed = true;
        }
        let disk = Self::default();
        disk.state().files = files;
        disk
    }

    /// The content of a file.
    pub fn content(&self, name: &str) -> Option<Vec<u8>> {
        self.state().files.get(name).map(|file| file.bytes.clone())
    }

    /// Puts a file there.
    pub fn set_content(&self, name: &str, bytes: Vec<u8>) {
        let file = Content {
            synced: bytes.clone(),
            bytes,
            is_listed: true,
        };
        self.state().files.insert(name.to_owned(), file);
    }
}

impl Storage for SimDisk {
    type File = SimFile;

    fn create(&self, name: &str) -> io::Result<SimFile> {
        let mut state = self.state();
        state.whole_step()?;
        state.files.insert(name.to_owned(), Content::default());
        Ok(SimFile(Arc::clone(&self.0), name.to_owned()))
    }

    fn open(&self, name: &str) -> io::Result<SimFile> {
        self.state().file(name)?;
        Ok(SimFile(Arc::clone(&self.0), name.to_owned()))
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let mut state = self.state();
        state.whole_step()?;
        let file = state.files.remove(from).ok_or(ErrorKind::NotFound)?;
        state.files.insert(to.to_owned(), file);
        Ok(())
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        let mut state = self.state();
        state.whole_step()?;
        state.files.remove(name);
        Ok(())
    }

    fn names(&self) -> io::Result<Vec<String>> {
        Ok(self.state().files.keys().cloned().collect())
    }

    fn sync(&self) -> io::Result<()> {
        let mut state = self.state();
        state.whole_step()?;
        for file in state.files.values_mut() {
            file.is_listed = true;
        }
        Ok(())
    }
}

impl SimFile {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl StoredFile for SimFile {
    fn size(&mut self) -> io::Result<u64> {
        Ok(self.state().file(&self.1)?.bytes.len() as u64)
    }

    fn read(&mut self, at: u64, into: &mut [u8]) -> io::Result<()> {
        let mut state = self.state();
        let bytes = &state.file(&self.1)?.bytes;
        let start = usize::try_from(at).map_err(io::Error::other)?;
        let part = bytes.get(start..).and_then(|rest| rest.get(..into.len()));
        into.copy_from_slice(part.ok_or(ErrorKind::UnexpectedEof)?);
        Ok(())
    }

    fn write(&mut self, at: u64, bytes: &[u8]) -> io::Result<()> {
        let mut state = self.state();
        let start = usize::try_from(at).map_err(io::Error::other)?;
        let stops = state.step()?;
        let used = state.used();
        let length = state.file(&self.1)?.bytes.len();
        let room = (state.room.saturating_sub(used)).saturating_add(length.saturating_sub(start));
        let (done, result) = if stops {
            let all = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
            let done = state.rng.below(all.saturating_add(1)) as usize;
            (done, Err(ErrorKind::NotConnected.into()))
        } else if bytes.len() > room {
            (room, Err(ErrorKind::StorageFull.into()))
        } else {
            (bytes.len(), Ok(()))
        };
        let content = &mut state.file(&self.1)?.bytes;
        if content.len() < start + done {
            content.resize(start + done, 0);
        }
        content[start..start + done].copy_from_slice(&bytes[..done]);
        result
    }

    fn truncate(&mut self, size: u64) -> io::Result<()> {
        let mut state = self.state();
        state.whole_step()?;
        let size = usize::try_from(size).map_err(io::Error::other)?;
        state.file(&self.1)?.bytes.truncate(size);
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        let mut state = self.state();
        state.whole_step()?;
        let file = state.file(&self.1)?;
        file.synced.clone_from(&file.bytes);
        Ok(())
    }
}
