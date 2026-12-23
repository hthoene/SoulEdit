//! Where files lie. Tests put a disk in memory here that fills up or loses power.

use std::fmt::Debug;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

/// A folder for the files of one session.
pub trait Storage: Debug + Send + Sync + 'static {
    /// An open file.
    type File: StoredFile;

    /// Makes an empty file, in place of one with the same name.
    fn create(&self, name: &str) -> io::Result<Self::File>;

    /// Opens a file that is there.
    fn open(&self, name: &str) -> io::Result<Self::File>;

    /// Gives a file another name, in place of one that has it.
    fn rename(&self, from: &str, to: &str) -> io::Result<()>;

    /// Deletes a file. One that is not there is no error.
    fn remove(&self, name: &str) -> io::Result<()>;

    /// The names of all files, in any order.
    fn names(&self) -> io::Result<Vec<String>>;

    /// Makes sure that new, renamed and deleted files stay so after a power failure.
    fn sync(&self) -> io::Result<()>;
}

/// An open file, read and written at any place.
pub trait StoredFile: Debug + Send + 'static {
    /// Its length in bytes.
    fn size(&mut self) -> io::Result<u64>;

    /// Fills the buffer; an error if the file ends before.
    fn read(&mut self, at: u64, into: &mut [u8]) -> io::Result<()>;

    /// Writes all bytes. After an error some of them may be there.
    fn write(&mut self, at: u64, bytes: &[u8]) -> io::Result<()>;

    /// Cuts off everything from `size` on.
    fn truncate(&mut self, size: u64) -> io::Result<()>;

    /// Makes sure that the content survives a power failure.
    fn sync(&mut self) -> io::Result<()>;
}

/// The same for whoever does not care what kind of folder it is.
pub(crate) trait Files: Debug + Send + Sync {
    fn create(&self, name: &str) -> io::Result<Box<dyn StoredFile>>;
    fn open(&self, name: &str) -> io::Result<Box<dyn StoredFile>>;
    fn remove(&self, name: &str) -> io::Result<()>;
    fn names(&self) -> io::Result<Vec<String>>;
    fn sync(&self) -> io::Result<()>;

    /// Deletes all files.
    fn clear(&self) -> io::Result<()> {
        self.names()?.iter().try_for_each(|name| self.remove(name))
    }
}

impl<S: Storage> Files for S {
    fn create(&self, name: &str) -> io::Result<Box<dyn StoredFile>> {
        Ok(Box::new(Storage::create(self, name)?))
    }

    fn open(&self, name: &str) -> io::Result<Box<dyn StoredFile>> {
        Ok(Box::new(Storage::open(self, name)?))
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        Storage::remove(self, name)
    }

    fn names(&self) -> io::Result<Vec<String>> {
        Storage::names(self)
    }

    fn sync(&self) -> io::Result<()> {
        Storage::sync(self)
    }
}

/// A folder on disk, made when the first file is.
#[derive(Clone, Debug)]
pub struct Folder(PathBuf);

impl Folder {
    /// The folder at a path.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }
}

impl Storage for Folder {
    type File = File;

    fn create(&self, name: &str) -> io::Result<File> {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(true);
        let path = self.0.join(name);
        match options.open(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir_all(&self.0)?;
                options.open(&path)
            }
            result => result,
        }
    }

    fn open(&self, name: &str) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(self.0.join(name))
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        fs::rename(self.0.join(from), self.0.join(to))
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        match fs::remove_file(self.0.join(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn names(&self) -> io::Result<Vec<String>> {
        let entries = match fs::read_dir(&self.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        // Names that are no text are none of ours.
        entries
            .filter_map(|entry| match entry {
                Ok(entry) => entry.file_name().into_string().ok().map(Ok),
                Err(error) => Some(Err(error)),
            })
            .collect()
    }

    fn sync(&self) -> io::Result<()> {
        // Not every system can open a folder or needs this; the content of files is safe anyway.
        if let Ok(folder) = File::open(&self.0) {
            let _ = folder.sync_all();
        }
        Ok(())
    }
}

impl StoredFile for File {
    fn size(&mut self) -> io::Result<u64> {
        Ok(self.metadata()?.len())
    }

    fn read(&mut self, at: u64, into: &mut [u8]) -> io::Result<()> {
        self.seek(SeekFrom::Start(at))?;
        self.read_exact(into)
    }

    fn write(&mut self, at: u64, bytes: &[u8]) -> io::Result<()> {
        self.seek(SeekFrom::Start(at))?;
        self.write_all(bytes)
    }

    fn truncate(&mut self, size: u64) -> io::Result<()> {
        self.set_len(size)
    }

    fn sync(&mut self) -> io::Result<()> {
        self.sync_data()
    }
}
