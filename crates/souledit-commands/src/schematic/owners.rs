//! Who has saved which file. Kept in the folder of the schematics itself, so that it goes where
//! they go; read when somebody saves or deletes, never held in memory.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::{fs, mem};

use soulkit::files;

/// No schematic, so no command can reach it.
const FILE: &str = "owners.json";

/// The key of each file whose player is known, and the player's UUID.
pub type Known = BTreeMap<String, String>;

/// Reads and writes the file one after the other.
#[derive(Debug, Default)]
pub struct Owners(Mutex<()>);

impl Owners {
    /// Asks or changes who owns what. A damaged file is put aside; then nobody owns anything.
    pub fn with<T>(&self, folder: &Path, work: impl FnOnce(&mut Known) -> T) -> io::Result<T> {
        let _one = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let path = folder.join(FILE);
        let mut known = read(&path)?;
        let before = known.clone();
        let out = work(&mut known);
        if known != before {
            let json = serde_json::to_vec_pretty(&known)?;
            files::write(&path, &json)?;
        }
        Ok(out)
    }
}

fn read(path: &Path) -> io::Result<Known> {
    let json = match fs::read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Known::new()),
        json => json?,
    };
    serde_json::from_slice(&json).or_else(|_| {
        files::put_aside(path)?;
        Ok(Known::new())
    })
}

/// The keys of the files that somebody has saved.
pub fn of<'a>(known: &'a Known, owner: &'a str) -> impl Iterator<Item = &'a String> {
    let theirs = known.iter().filter(move |(_, whose)| *whose == owner);
    theirs.map(|(key, _)| key)
}

/// How many files somebody has and how many bytes they take, without the one that is about to be
/// replaced. Forgets files that are gone.
pub fn used(known: &mut Known, folder: &Path, owner: &str, replaced: &str) -> (u64, u64) {
    let (mut files, mut bytes) = (0, 0);
    let all = mem::take(known);
    *known = all
        .into_iter()
        .filter(|(key, whose)| {
            if whose != owner || key == replaced {
                return true;
            }
            match fs::metadata(folder.join(key)) {
                Ok(data) => {
                    files += 1;
                    bytes += data.len();
                    true
                }
                Err(error) => error.kind() != ErrorKind::NotFound,
            }
        })
        .collect();
    (files, bytes)
}
