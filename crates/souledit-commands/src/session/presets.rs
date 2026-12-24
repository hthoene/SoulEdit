//! The brushes that are saved for everybody.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use soulkit::files;

use super::Preset;

/// Brushes by their names, in one file that does not exist before the first one is saved.
#[derive(Debug)]
pub struct SharedPresets {
    file: PathBuf,
    /// What the file holds; `None` as long as it has not been read.
    known: Mutex<Option<BTreeMap<String, Preset>>>,
    /// Held while the file is read or written. Whoever only looks does not wait for that.
    at_work: Mutex<()>,
}

impl SharedPresets {
    /// Those in this file, which is not read yet.
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            known: Mutex::default(),
            at_work: Mutex::default(),
        }
    }

    fn known(&self) -> MutexGuard<'_, Option<BTreeMap<String, Preset>>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Copies something out; there are none before the file is read.
    pub fn with<T>(&self, read: impl FnOnce(&BTreeMap<String, Preset>) -> T) -> T {
        match &*self.known() {
            Some(all) => read(all),
            None => read(&BTreeMap::new()),
        }
    }

    /// Reads the file if that has not happened yet. A damaged one is put aside; the error says so.
    /// Touches files.
    pub fn load(&self) -> io::Result<()> {
        let _at_work = self.at_work.lock().unwrap_or_else(PoisonError::into_inner);
        self.read()
    }

    fn read(&self) -> io::Result<()> {
        if self.known().is_some() {
            return Ok(());
        }
        let content = match std::fs::read(&self.file) {
            Err(error) if error.kind() == ErrorKind::NotFound => BTreeMap::new(),
            read => match serde_json::from_slice(&read?) {
                Ok(content) => content,
                Err(error) => {
                    files::put_aside(&self.file)?;
                    *self.known() = Some(BTreeMap::new());
                    return Err(io::Error::new(ErrorKind::InvalidData, error));
                }
            },
        };
        *self.known() = Some(content);
        Ok(())
    }

    /// Changes them and writes the file. If that fails, or `change` does, nothing is changed.
    /// Touches files.
    pub fn change<T, E>(
        &self,
        change: impl FnOnce(&mut BTreeMap<String, Preset>) -> Result<T, E>,
    ) -> io::Result<Result<T, E>> {
        let _at_work = self.at_work.lock().unwrap_or_else(PoisonError::into_inner);
        self.read()?;
        let mut all = self.with(BTreeMap::clone);
        let answer = change(&mut all);
        if answer.is_ok() {
            files::write(&self.file, &serde_json::to_vec(&all)?)?;
            *self.known() = Some(all);
        }
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brushes_for_everybody_outlive_the_server_and_a_damaged_file() {
        let file = soulkit::testing::folder("shared-presets").join("brushes.json");
        let shared = SharedPresets::new(file.clone());
        let insert = |all: &mut BTreeMap<String, Preset>| {
            all.insert("a".to_owned(), Preset::default());
            Ok::<_, ()>(())
        };
        shared.change(insert).unwrap().unwrap();
        let refused = shared.change(|all| {
            all.clear();
            Err::<(), _>(())
        });
        assert_eq!(refused.unwrap(), Err(()));
        let shared = SharedPresets::new(file.clone());
        assert!(shared.with(BTreeMap::is_empty));
        shared.load().unwrap();
        assert!(shared.with(|all| all.contains_key("a")));

        std::fs::write(&file, "{").unwrap();
        let shared = SharedPresets::new(file.clone());
        assert!(shared.load().is_err());
        assert!(file.with_extension("json.damaged").exists());
        shared.change(insert).unwrap().unwrap();
        assert!(file.exists());
    }
}
